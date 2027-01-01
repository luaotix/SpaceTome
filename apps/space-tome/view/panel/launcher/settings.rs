//! One navigation model for host commands and launch preferences. Nested
//! editors keep draft text in native EDITs; only Apply writes their data.
use super::*;

use windows_sys::Win32::UI::Controls::EM_SETSEL;

pub(super) const SECTIONS:[(Section,&str,&str,&str);13]=[
    (Section::Dashboard,"主面板","常规 概览 展开 今日摘要 数据栏 常用工具 拖放 排序 主面板 最近使用 已固定 运行状态","grid"),
    (Section::Appearance,"外观与主题","全局主题 模块外观 跟随 排除 独立主题 换肤 主题动态 动画 动效 极光 轻微 自然","palette"),
    (Section::Search,"搜索与启动","应用来源 Google 谷歌 主面板 文件 Everything 网页直达 网址 网站 快捷键 数量 历史记录 筛选 目录 位置 文件夹","search"),
    (Section::Keys,"快捷键","空格快捷键 Ctrl Alt Shift 主面板 Google 搜索 快捷键设置 按词移动 第三候选 右空格 快捷键速查 操作表 便笺 剪藏 收藏 文匣 迹录 窗序 窗口布局 混音 机况 应用网络 屏幕取色 取色 SpaceColor SpaceTome 设置 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 重载","keys"),
    (Section::Control,"键控","SpaceKeys 键盘配列 标准 108 键 导入 双空格 空格键 增强 移动 光标 按词移动 第三候选 右空格 标点 配对 暂停 恢复","control"),
    (Section::Input,"键迹与迹录","键盘 鼠标 统计 保存记录 保存统计 打字 写作 记录 暂停键迹","bars"),
    (Section::Monitor,"机况与任务栏","网络 流量 读数 提醒 网卡 应用网络 显示任务栏读数 隐藏读数 任务栏开关","monitor"),
    (Section::Sound,"混音","声音 音频 音量 播放设备","mix"),
    (Section::Notes,"便笺","便签 笔记 纸张 分栏","note"),
    (Section::Snippets,"剪藏","剪藏设置 文匣设置 短语 标签 收藏 新建短语 剪藏字号 剪贴板 记录 表情 符号 颜文字 快捷键","drawer"),
    (Section::Layout,"窗序","窗口布局 布局 SpaceLayout 自动归位 窗口恢复 方案","layout"),
    (Section::Data,"数据与备份","资料 历史 配置 存储 目录 备份 恢复 还原 文匣 剪藏 便笺 自动清理 自动删除 容量 上限 清理量 不限 版本 保留","database"),
    (Section::About,"关于","SpaceTome 版本 产品介绍 软件说明 本地数据 隐私 唤出诊断 快捷键诊断","info"),
];
pub(super) const FILTER_TABS: [(Editor, &str); 3] = [
    (Editor::Type, "文件类型"),
    (Editor::Folder, "常用文件夹"),
    (Editor::Filters, "筛选快捷键"),
];

impl SearchLimit {
    pub(super) fn display(self, cfg: &Config) -> (&'static str, usize) {
        match self {
            Self::Apps => ("应用与网页", cfg.app_rows),
            Self::Files => ("Everything 文件", cfg.file_rows),
            Self::History => ("搜索历史", cfg.history_rows),
        }
    }

    fn step(self, cfg: &mut Config, delta: i32) {
        let value = match self {
            Self::Apps => &mut cfg.app_rows,
            Self::Files => &mut cfg.file_rows,
            Self::History => &mut cfg.history_rows,
        };
        *value = (*value as i32 + delta).clamp(1, 10) as usize;
    }
}

#[test]
fn search_limits_keep_their_labels_values_and_bounds() {
    let mut cfg = Config {
        app_rows: 9,
        file_rows: 8,
        history_rows: 5,
        ..Config::default()
    };
    for (limit, label, start) in [
        (SearchLimit::History, "搜索历史", 5),
        (SearchLimit::Apps, "应用与网页", 9),
        (SearchLimit::Files, "Everything 文件", 8),
    ] {
        assert_eq!(limit.display(&cfg), (label, start));
        for _ in 0..10 {
            limit.step(&mut cfg, -1);
        }
        assert_eq!(limit.display(&cfg), (label, 1));
        for _ in 0..10 {
            limit.step(&mut cfg, 1);
        }
        assert_eq!(limit.display(&cfg), (label, 10));
    }
}

impl State {
    fn apply_appearance(&mut self) {
        let was_desk = self.is_desk();
        let arranging = self.decorating();
        self.theme.clone_from(&self.appearance.settings().theme);
        if was_desk != self.is_desk() {
            self.put_desk_away();
            self.hover = None;
            self.down = None;
            self.stop_icons();
            if was_desk {
                unsafe {
                    KillTimer(self.h, window::DROP_TILES);
                }
                desk::art::release()
            }
        }
        self.highlight_current_theme();
        self.recolor_tip();
        crate::view::appearance::install(self.appearance.settings());
        self.publish_appearance();
        self.recolor();
        if arranging && !self.decorating() {
            self.focus()
        }
        crate::view::appearance::repaint();
    }
    pub(super) fn refresh_appearance(&mut self) {
        if self.appearance.refresh() {
            self.apply_appearance();
        }
    }
    fn change_appearance(&mut self, change: impl FnOnce(&mut space_theme::Settings)) {
        if self.appearance.update(change).is_err() {
            self.notice = "主题未保存，请检查外观配置或重新选择".into();
            self.refresh_appearance();
            self.invalidate();
            return;
        }
        self.apply_appearance();
    }
    pub(super) fn gallery(&self) -> Option<space_theme::Module> {
        if self.page != Page::Settings
            || self.options.section != Section::Appearance
            || self.options.editor != Editor::None
        {
            return None;
        }
        if let AppearancePage::Choose(module) = self.options.appearance {
            if !self.appearance.settings().resolve(module).native {
                return Some(module);
            }
        }
        None
    }
    fn open_appearance(&mut self, page: AppearancePage) {
        if self.page != Page::Settings
            || self.options.section != Section::Appearance
            || self.finding()
        {
            self.enter_settings(Section::Appearance, 0);
        }
        self.options.appearance = page;
        self.leave_find();
        self.dismiss_tip();
        self.hover = None;
        self.highlight_current_theme();
        self.arrange(false);
        self.focus();
    }
    pub(super) fn highlight_current_theme(&mut self) {
        let Some(module) = self.gallery() else { return };
        let value = self.appearance.settings().resolve(module);
        let current = if value.follows {
            self.theme.as_str()
        } else {
            value.theme.id
        };
        let index = self
            .options
            .themes()
            .position(|t| t.id == current)
            .unwrap_or_default();
        self.options.find_selected = index;
    }
    pub(super) fn gallery_step(&mut self, delta: isize) {
        let count = self.options.themes().count();
        if count == 0 {
            return;
        }
        let index = self
            .options
            .find_selected
            .saturating_add_signed(delta)
            .min(count - 1);
        self.track(false, |s| s.options.find_selected = index);
        self.hover = None;
        self.arrange(false);
    }
    pub(super) fn finding(&self) -> bool {
        self.gallery().is_none() && !self.filters_backups() && !self.options.find.trim().is_empty()
    }
    pub(super) fn setting_matches(&self) -> Vec<(&'static str, Op)> {
        let q = self.options.find.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&q);
        let mut hits = vec![];
        for (label, terms, op) in [
            ("查看备份与恢复", "恢复 还原 备份版本", Op::Backups),
            (
                "开源许可与致谢",
                "GPL GPLv3 GPL-3.0-only 开源协议 许可证 第三方 QcClip 品牌使用 对应源码",
                Op::About(AboutPage::Credits),
            ),
            (
                "显示项目",
                "机况 读数 标签 改名 排序",
                Op::MonitorSettings(0),
            ),
            (
                "任务栏排版",
                "机况 任务栏 字体 颜色 让位 轮显",
                Op::MonitorSettings(1),
            ),
            (
                "任务栏外观",
                "任务栏 透明 亚克力 桌面 最大化 开始菜单 搜索 任务视图 节能模式 分隔线",
                Op::MonitorSettings(5),
            ),
            (
                "网卡与采样",
                "网络 单位 比特 网速 采样间隔",
                Op::MonitorSettings(2),
            ),
            (
                "应用流量与刷新间隔",
                "弹窗 刷新间隔 网络 记录 导出 CSV",
                Op::MonitorSettings(4),
            ),
            ("机况提醒", "流量提醒 阈值 通知", Op::MonitorSettings(3)),
            (
                "硬件采集",
                "机况 温度 历史 显卡 硬盘 CPU GPU",
                Op::MonitorSettings(6),
            ),
            (
                "主面板",
                "运行状态 保存统计",
                Op::Section(Section::Dashboard),
            ),
            ("字体与缩放","字体 字号 缩放 面板外观 SpaceColor 取色字体 调色字体",Op::Appearance(AppearancePage::Typography)),
            ("恢复上次页面", "再次唤出 关闭后 还原 页面记忆 恢复时间 30 秒 半分钟", Op::Section(Section::Dashboard)),
            ("首页布局","面板宽度 最少列数 最多列数 最近使用 固定项 两排 已固定 数据摘要 指标 排序 打字 按键 点击 写作 流量 在线 下载 上传 CPU 内存 上行 下行",Op::Edit(Editor::Home)),
            ("便笺操作表", "便笺内部快捷键 窗序操作表", Op::Command(frame::TOOLS_HELP)),
            ("剪藏快捷键", "文匣快捷键 剪藏内部快捷键 表情 符号 颜文字 纯文本 历史记录", Op::Command(catalog::CLIP_KEYS)),
            ("剪藏设置", "剪藏字号 剪藏字体 剪藏记录 剪藏应用范围", Op::Command(catalog::SNIPPET_PREFS)),
            ("网页直达", "网址 网站", Op::Edit(Editor::Site)),
            ("Everything 文件类型", "扩展名 类型", Op::Edit(Editor::Type)),
            (
                "Everything 常用文件夹",
                "筛选位置 路径",
                Op::Edit(Editor::Folder),
            ),
            ("应用来源", "添加目录 扫描", Op::Edit(Editor::Apps)),
            (
                "搜索结果与历史条数",
                "数量 记录 直选 数字",
                Op::Section(Section::Search),
            ),
        ] {
            let custom = match op {
                Op::Edit(Editor::Site) => self
                    .cfg
                    .sites
                    .iter()
                    .any(|s| has(&s.name) || has(&s.folder) || has(sites::host(&s.url))),
                Op::Edit(Editor::Type) => self
                    .cfg
                    .filters
                    .types
                    .iter()
                    .any(|s| has(&s.name) || has(&s.value)),
                Op::Edit(Editor::Folder) => self.cfg.filters.folders.iter().any(|s| has(&s.name)),
                _ => false,
            };
            if custom || has(label) || has(terms) {
                hits.push((label, op));
            }
        }
        if space_theme::search(&q).next().is_some() && !q.is_empty() {
            hits.push((
                "全局主题",
                Op::Appearance(AppearancePage::Choose(space_theme::Module::Host)),
            ));
        }
        for (section, name, tags, _) in SECTIONS {
            if (has(name) || has(tags)) && !hits.iter().any(|(_, op)| *op == Op::Section(section)) {
                hits.push((name, Op::Section(section)));
            }
        }
        let query = q
            .replace([' ', '＋', '+'], "")
            .replace("space", "空格")
            .replace("enter", "回车")
            .replace(',', "逗号");
        if has("编号显示延迟 数字提示 长按空格") {
            hits.push(("编号显示延迟", Op::GoKey(KeyLine::Delay)));
        }
        // A bare module name also identifies a settings section. Keep its
        // settings in their usual order. Explicit shortcut queries take
        // precedence unless they already name a module's own key editor.
        let section = SECTIONS.iter().any(|(_, name, _, _)| has(name));
        // Keep the existing "文匣快捷键" alias for the internal clipboard
        // editor. "文匣唤出键" identifies the host's independent global action.
        let exact_setting = hits.iter().any(|(name, op)| {
            name.to_lowercase() == q
                || (q == "文匣快捷键" && *op == Op::Command(catalog::CLIP_KEYS))
        });
        let key_query = q
            .strip_suffix("快捷键")
            .or_else(|| q.strip_suffix("唤出键"))
            .map(str::trim);
        for id in shortcuts::all() {
            if !self.command_visible(id) {
                continue;
            }
            let k = self.key_for(id);
            let label = shortcuts::name(id);
            let explicit_key = key_query.is_some_and(|name| name == label.to_lowercase());
            let keys = k.label().to_lowercase().replace([' ', '+'], "");
            let digit_query = hotkey::is_prefix(id)
                && query
                    .strip_prefix(keys.trim_end_matches("数字"))
                    .is_some_and(|t| t.len() == 1 && t.as_bytes()[0].is_ascii_digit());
            if has(label)
                || explicit_key
                || matches!(id, 0 | 54 | 55) && has(crate::commands::title(id.into()))
                || has(KeyLine::Action(id).title())
                || id == hotkey::PIN && has("固定窗口 固定当前窗口 自动消失 保持打开")
                || id == hotkey::OVERVIEW && has("概览 展开 收起 返回首页")
                || id == hotkey::FILES && has("文件搜索")
                || id == hotkey::FIXED && has("固定项")
                || k != prefs::NONE && (keys.contains(&query) || digit_query)
            {
                let hit = (label, Op::GoKey(KeyLine::Action(id)));
                if !section && label.to_lowercase() == q
                    || explicit_key && !exact_setting
                    || k != prefs::NONE && (keys == query || digit_query)
                {
                    hits.insert(0, hit);
                } else {
                    hits.push(hit);
                }
            }
        }
        hits
    }
    pub(super) fn form_fields(&self, fields: &mut [Option<(Box2, &'static str)>; 5]) {
        if self.finding() {
            return;
        }
        let (y, hint, width) = match self.options.editor {
            Editor::Site => {
                fields[4] = Some((Box2(284, 203, 188, 24), "文件夹名，可新建"));
                (151, "网址，如 https://example.com", 400)
            }
            Editor::Type => (233, "扩展名，如 pdf 或 doc;docx", 394),
            Editor::Folder => (233, "绝对路径，如 E:\\资料", 330),
            Editor::Alias => {
                fields[2] = Some((Box2(272, 208, 554, 24), "多个别名用空格或逗号隔开"));
                return;
            }
            _ => return,
        };
        fields[2] = Some((Box2(262, y, 138, 24), "名称"));
        fields[3] = Some((Box2(438, y, width, 24), hint));
    }
    pub(super) fn leave_find(&mut self) {
        self.options.find.clear();
        self.options.find_selected = 0;
        self.options.offset = 0;
        window::set(self.edits[1], "");
    }
    pub(super) fn native_target(&self) -> Option<(editor::Page, usize)> {
        if self.page != Page::Settings || self.finding() || self.options.editor != Editor::None {
            return None;
        }
        match self.options.section {
            Section::Appearance if self.options.appearance == AppearancePage::Typography => {
                Some((editor::Page::Appearance, 0))
            }
            Section::Monitor => Some((editor::Page::SpaceMonitor, self.monitor_tab)),
            _ => None,
        }
    }
    fn storage_action(&mut self, op: Op) {
        let Some(Ok(policy)) = self.options.backups else {
            return;
        };
        let mut draft = self.options.budget.unwrap_or(policy.limits());
        // Backup rules are read-only. Browsing never changes these drafts.
        // Applying the pair together avoids a sweep during intermediate steps.
        let result = match op {
            Op::BudgetUnlimited(i) => {
                draft[i].enabled = !draft[i].enabled;
                Ok(policy)
            }
            Op::Budget(i, which, increase) => {
                draft[i] = draft[i].step(CleanupKind::ALL[i], which, increase);
                draft[i].enabled = true;
                Ok(policy)
            }
            Op::BudgetDefault => {
                draft = BackupPolicy::default().limits();
                Ok(policy)
            }
            Op::BudgetCancel => {
                draft = policy.limits();
                Ok(policy)
            }
            Op::BudgetApply => policy.set_limits(&editor::root(), draft),
            _ => return,
        };
        match result {
            Ok(next) => {
                if matches!(op, Op::BudgetApply) {
                    crate::clip::reload_limits(editor::root());
                }
                self.options.budget = (draft != next.limits()).then_some(draft);
                self.options.backups = Some(Ok(next));
            }
            Err(_) => {
                self.load_backups();
                self.error("设置未保存，已重新读取当前的数据与备份规则。");
            }
        }
    }

    pub(super) fn load_backups(&mut self) {
        if self.options.section == Section::Data {
            let root = editor::root();
            self.options.budget = None;
            self.options.backups = match space_storage::bundle::active(&root) {
                Ok(false) => None,
                Ok(true) => Some(space_storage::protection::Policy::load(&root).map_err(|_| ())),
                Err(_) => Some(Err(())),
            };
        }
    }
    pub(super) fn enter_settings(&mut self, section: Section, tab: usize) {
        self.recovery.close();
        if self.page != Page::Settings {
            self.origin = Origin::Panel {
                page: self.page,
                position: self.position(),
                picker: self.picker.take(),
            };
            self.page = Page::Settings;
        }
        self.find_return = None;
        self.monitor_tab = tab;
        self.options = Options {
            section,
            ..Options::new()
        };
        self.load_backups();
        self.leave_find();
        self.form(None);
        self.refresh();
    }
    pub(super) fn settings_back(&mut self) {
        if self.native_page.is_some() && editor::nested() {
            unsafe { editor::back(settings_hwnd()) }
        } else if self.finding() {
            self.leave_find();
            self.arrange(false);
            self.focus();
        } else if self.options.recovery.is_some() {
            self.back_from_recovery();
        } else if self.options.section == Section::About
            && self.options.about != AboutPage::Overview
        {
            self.setting(Op::About(AboutPage::Overview));
        } else if let Some((options, tab, fields)) = self.find_return.take() {
            self.options = options;
            self.resume_recovery();
            self.monitor_tab = tab;
            window::set(self.edits[1], &self.options.find);
            for (h, data) in self.edits[2..].iter().zip(fields) {
                window::set(*h, &data)
            }
            self.arrange(false);
            self.focus();
        } else if self.options.appearance != AppearancePage::Overview {
            self.open_appearance(AppearancePage::Overview);
        } else if self.options.editor != Editor::None && !self.options.direct {
            self.setting(Op::Section(self.options.section));
        } else {
            match std::mem::replace(&mut self.origin, Origin::External) {
                Origin::Panel {
                    page,
                    picker,
                    position,
                } => {
                    self.page = page;
                    self.picker = picker;
                    if let Some(picker) = picker {
                        self.choices = match picker {
                            Picker::Location => files::locations(&self.cfg.filters),
                            Picker::Kind => files::kinds(&self.cfg.filters),
                        };
                    }
                    self.restore_position(position);
                    self.focus();
                }
                Origin::Network(view) => {
                    let onward = self.park_network_settings();
                    self.hide(false);
                    unsafe { view.resume(onward) }
                }
                Origin::External => self.hide(false),
            }
        }
    }
    pub(super) fn settings_key(&mut self, vk: u16, mods: u32, repeat: bool) -> bool {
        if self.options.recovery.is_some() && !self.finding() && self.recovery_key(vk, mods, repeat)
        {
            return true;
        }
        if let Some(id) = self.options.recording {
            if unsafe { GetFocus() } == self.h && !self.finding() {
                if repeat {
                    return true;
                }
                match (vk, mods) {
                    (VK_ESCAPE, _) => {
                        self.options.recording = None;
                        self.notice.clear();
                        self.options.exchange = None;
                        self.focus();
                        self.arrange(false);
                    }
                    (VK_DELETE, 0) => self.assign_function(id, prefs::NONE),
                    (VK_RETURN, 0) if self.options.exchange.is_some() => {
                        self.perform(Op::ConfirmExchange)
                    }
                    (VK_SPACE, 0) if id < 60 => {}
                    (VK_SPACE, 1..=7) => {
                        self.options.held_space = Some(mods);
                        self.invalidate();
                    }
                    (48..=57 | 65..=90 | 112..=123, _) if self.options.held_space == Some(mods) => {
                        self.assign_function(id, prefs::key(prefs::SPACE | mods, vk.into()))
                    }
                    (VK_F1..=VK_F12, 0) if id < 60 => {
                        self.assign_function(id, prefs::key(prefs::SPACE, vk.into()))
                    }
                    (9 | 13 | 32 | 48..=57 | 65..=90 | 112..=123 | 188, _) => {
                        self.assign_function(id, prefs::key(mods, vk.into()))
                    }
                    _ => {}
                }
                return true;
            }
            self.options.recording = None;
            self.options.exchange = None;
        }
        if vk == VK_ESCAPE && self.options.exchange.is_some() {
            self.perform(Op::CancelFunction);
            return true;
        }
        if let Some(module) = self.gallery() {
            if mods == 0 && !self.composing {
                match vk {
                    VK_ESCAPE if !self.options.find.is_empty() => {
                        self.leave_find();
                        self.highlight_current_theme();
                        self.arrange(false);
                        return true;
                    }
                    VK_LEFT | VK_RIGHT if self.options.find.is_empty() => {
                        self.gallery_step(if vk == VK_LEFT { -1 } else { 1 });
                        return true;
                    }
                    VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                        let step = if matches!(vk, VK_PRIOR | VK_NEXT) {
                            THEMES_PER_PAGE as isize
                        } else if self.options.find.is_empty() {
                            2
                        } else {
                            1
                        };
                        self.gallery_step(if matches!(vk, VK_UP | VK_PRIOR) {
                            -step
                        } else {
                            step
                        });
                        return true;
                    }
                    VK_RETURN => {
                        if !repeat {
                            let picked = self
                                .options
                                .themes()
                                .nth(self.options.find_selected)
                                .map(|t| t.id);
                            if let Some(id) = picked {
                                self.perform(if module == space_theme::Module::Host {
                                    Op::SelectTheme(id)
                                } else {
                                    Op::PinTheme(module, id)
                                });
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }
        }
        if vk == VK_ESCAPE {
            if !repeat {
                self.perform(Op::Back);
            }
            return true;
        }
        match (vk, mods) {
            (VK_UP | VK_DOWN, 0) if self.finding() => {
                let n = self.setting_matches().len();
                if n > 0 {
                    let i = self.options.find_selected;
                    let next = (i + if vk == VK_UP { n - 1 } else { 1 }) % n;
                    let step = self.per_page();
                    self.options.find_selected = next;
                    self.options.offset = next / step * step;
                    self.hover = None;
                    self.arrange(false);
                }
                return true;
            }
            (VK_RETURN, 0) => {
                if repeat {
                    return true;
                }
                if self.finding() {
                    self.perform(Op::SettingHit(self.options.find_selected));
                } else if matches!(
                    self.options.editor,
                    Editor::Site | Editor::Type | Editor::Folder | Editor::Alias
                ) {
                    self.perform(Op::Commit);
                }
                return true;
            }
            (VK_TAB, 0 | 4) => {
                let fields: Vec<_> = self.edits[1..]
                    .iter()
                    .copied()
                    .filter(|&e| window::shown(e))
                    .collect();
                if fields.is_empty() {
                    return true;
                }
                let n = fields.len();
                let i = fields
                    .iter()
                    .position(|&e| e == unsafe { GetFocus() })
                    .unwrap_or(0);
                unsafe {
                    SetFocus(fields[(i + if mods == 0 { 1 } else { n - 1 }) % n]);
                }
                return true;
            }
            (VK_A, 2) | (VK_F, 2) => {
                let edit = if vk == VK_F {
                    self.edits[1]
                } else {
                    unsafe { GetFocus() }
                };
                if self.edits.contains(&edit) {
                    unsafe {
                        SetFocus(edit);
                        SendMessageW(edit, EM_SETSEL, 0, -1);
                    }
                }
                return true;
            }
            (VK_NEXT | VK_PRIOR, 0) => {
                self.settings_scroll(vk == VK_NEXT);
                return true;
            }
            _ => {}
        }
        false
    }
    pub(super) fn per_page(&self) -> usize {
        if self.finding() {
            10
        } else {
            match self.options.editor {
                Editor::Apps => 8,
                Editor::Site => 8,
                _ => 6,
            }
        }
    }
    pub(super) fn managed_items(&self) -> usize {
        if self.finding() {
            return self.setting_matches().len();
        }
        match self.options.editor {
            Editor::Site => self.visible_sites().len(),
            Editor::Type => self.cfg.filters.types.len(),
            Editor::Folder => self.cfg.filters.folders.len(),
            Editor::Apps => self.cfg.extra.len(),
            _ => 0,
        }
    }
    pub(super) fn settings_scroll(&mut self, next: bool) {
        if self.options.recovery.is_some() && !self.finding() {
            self.recovery_scroll(next);
            return;
        }
        if self.gallery().is_some() {
            let step = THEMES_PER_PAGE as isize;
            self.gallery_step(if next { step } else { -step });
            return;
        }
        if self.options.section == Section::Keys && !self.finding() {
            if self.options.recording.is_some()
                || self.options.prefix.is_some()
                || self.options.exchange.is_some()
            {
                return;
            }
            let max = self.key_lines().len().saturating_sub(shortcuts::KEY_ROWS);
            let pos = self.options.key_offset.min(max);
            self.options.key_offset = if next {
                (pos + 3).min(max)
            } else {
                pos.saturating_sub(3)
            };
            self.options.highlight = None;
            self.hover = None;
            self.arrange(false);
            return;
        }
        let count = self.managed_items();
        let step = self.per_page();
        if next && self.options.offset + step < count {
            self.options.offset += step;
        } else if !next {
            self.options.offset = self.options.offset.saturating_sub(step);
        }
        if self.finding() {
            self.options.find_selected = self.options.offset;
        }
        self.options.confirm = None;
        self.arrange(false);
    }
    pub(super) fn form(&mut self, at: Option<usize>) {
        self.options.at = at;
        self.options.confirm = None;
        for (h, value) in self.edits[2..].iter().zip(self.saved_fields()) {
            window::set(*h, value);
        }
    }
    // Use the exact same values as the form loader, including a newly
    // selected site folder. Merely visiting a form is safe to dismiss.
    pub(super) fn pending_form(&self) -> bool {
        matches!(
            self.options.editor,
            Editor::Site | Editor::Folder | Editor::Type | Editor::Alias
        ) && self.edits[2..]
            .iter()
            .zip(self.saved_fields())
            .any(|(h, value)| window::text(*h) != value)
    }
    fn saved_fields(&self) -> [&str; 3] {
        let at = self.options.at;
        let pair = match self.options.editor {
            Editor::Site => at
                .and_then(|i| self.cfg.sites.get(i))
                .map(|s| (&s.name, &s.url)),
            Editor::Type => at
                .and_then(|i| self.cfg.filters.types.get(i))
                .map(|r| (&r.name, &r.value)),
            Editor::Folder => at
                .and_then(|i| self.cfg.filters.folders.get(i))
                .map(|r| (&r.name, &r.value)),
            _ => None,
        };
        let (name, value) = pair
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .unwrap_or(("", ""));
        let alias = self
            .options
            .alias
            .as_ref()
            .and_then(|row| self.cfg.aliases.get(&row.id));
        let name = if self.options.editor == Editor::Alias {
            alias.map_or("", String::as_str)
        } else {
            name
        };
        let folder = at
            .and_then(|i| self.cfg.sites.get(i))
            .map(|s| s.folder.as_str())
            .or(self.options.site_folder.as_deref())
            .unwrap_or("");
        [
            name,
            value,
            if self.options.editor == Editor::Site {
                folder
            } else {
                ""
            },
        ]
    }
    fn commit_form(&mut self) {
        let name = window::text(self.edits[2]);
        let value = window::text(self.edits[3]);
        let (name, value) = (name.trim(), value.trim());
        let at = self.options.at;
        if self.options.editor == Editor::Alias {
            if let Some(row) = self.options.alias.clone() {
                if self.update(|cfg| {
                    if name.is_empty() {
                        cfg.aliases.remove(&row.id);
                    } else {
                        cfg.aliases.insert(row.id.clone(), name.into());
                    }
                }) {
                    self.settings_back();
                }
            }
            return;
        }
        if name.is_empty() || name.chars().count() > 50 {
            return self.error("请输入名称，最多 50 个字符");
        }
        let is_site = self.options.editor == Editor::Site;
        let count = if is_site {
            self.cfg.sites.len()
        } else {
            self.managed_items()
        };
        if at.is_some_and(|i| i >= count) {
            return self.error("请重新选择要修改的项目");
        }
        let duplicate =
            |i: usize, s: &str| Some(i) != at && s.to_lowercase() == name.to_lowercase();
        let ok = match self.options.editor {
            Editor::Site => {
                let Some(url) = prefs::url(value) else {
                    return self.error("请输入有效的 HTTP 或 HTTPS 网址");
                };
                if self
                    .cfg
                    .sites
                    .iter()
                    .enumerate()
                    .any(|(i, s)| duplicate(i, &s.name))
                {
                    return self.error("这个网页名称已使用");
                }
                let id = match at {
                    Some(i) => self.cfg.sites[i].id.clone(),
                    None => match space_platform::random_id() {
                        Ok(id) => id,
                        Err(_) => return self.error("无法生成网页编号"),
                    },
                };
                let input = window::text(self.edits[4]);
                let folder = input.trim();
                if folder.chars().count() > 24
                    || folder.chars().any(char::is_control)
                    || matches!(folder, "全部" | "未分类")
                {
                    return self.error("文件夹名最多 24 字，留空即为未分类");
                }
                let folder = self
                    .cfg
                    .sites
                    .iter()
                    .find(|s| s.folder.eq_ignore_ascii_case(folder))
                    .map_or(folder, |s| s.folder.as_str())
                    .to_owned();
                let site = prefs::Site {
                    folder,
                    name: name.into(),
                    id,
                    url,
                };
                self.update(|cfg| {
                    if let Some(i) = at {
                        cfg.sites[i] = site;
                    } else {
                        cfg.sites.push(site);
                    }
                })
            }
            Editor::Type | Editor::Folder => {
                let kind = self.options.editor == Editor::Type;
                let items = if kind {
                    &self.cfg.filters.types
                } else {
                    &self.cfg.filters.folders
                };
                if items.iter().enumerate().any(|(i, s)| duplicate(i, &s.name)) {
                    return self.error("这个筛选名称已使用");
                }
                let normalized = if kind {
                    let Some(ext) = prefs::extensions(value) else {
                        return self.error("请输入扩展名，如 pdf 或 doc;docx");
                    };
                    ext
                } else {
                    let path = value.replace('/', "\\");
                    if !catalog::local(&path) || path[2..].contains(['*', '?', ':', '|', '<', '>'])
                    {
                        return self.error("请输入完整的文件夹路径，例如 E:\\资料");
                    }
                    path
                };
                let rule = Rule::new(name, &normalized);
                self.update(|cfg| {
                    let list = if kind {
                        &mut cfg.filters.types
                    } else {
                        &mut cfg.filters.folders
                    };
                    if let Some(i) = at {
                        list[i] = rule;
                    } else {
                        list.push(rule);
                    }
                })
            }
            _ => return,
        };
        if ok {
            self.index.sync(&self.cfg);
            if self.options.editor != Editor::Site {
                self.clear_filters();
            }
            if is_site {
                let i = at.unwrap_or(self.cfg.sites.len() - 1);
                if self.options.site_folder.is_some() {
                    self.options.site_folder = Some(self.cfg.sites[i].folder.clone());
                }
                self.options.offset = self
                    .visible_sites()
                    .iter()
                    .position(|&ix| ix == i)
                    .unwrap_or(0)
                    / self.per_page()
                    * self.per_page();
            } else if at.is_none() {
                let step = self.per_page();
                self.options.offset = self.managed_items().saturating_sub(1) / step * step;
            }
            self.form(None);
            self.focus();
        }
    }
}

impl State {
    fn manage(&mut self, op: Op, i: usize) {
        // Row operations carry the stable index in the full list. Only navigation
        // and the choice of a swap neighbour use the filtered positions.
        let visible = (self.options.editor == Editor::Site).then(|| self.visible_sites());
        let position = match &visible {
            Some(indices) => match indices.iter().position(|&ix| ix == i) {
                Some(pos) => pos,
                None => return,
            },
            None if i < self.managed_items() => i,
            None => return,
        };
        if matches!(op, Op::Manage(_)) {
            self.options.offset = position / self.per_page() * self.per_page();
            self.form(Some(i));
            self.focus();
            return;
        }
        let remove = matches!(op, Op::Remove(_));
        if remove && self.options.confirm != Some(i) {
            self.options.confirm = Some(i);
            return;
        }
        let target = if remove {
            position
        } else if matches!(op, Op::Up(_)) {
            position.saturating_sub(1)
        } else {
            (position + 1).min(self.managed_items() - 1)
        };
        let to = visible.as_ref().map_or(target, |v| v[target]);
        let editor = self.options.editor;
        if !self.update(|cfg| match editor {
            Editor::Site => {
                if remove {
                    let site = cfg.sites.remove(i);
                    cfg.forget(&site.key());
                } else {
                    cfg.sites.swap(i, to);
                }
            }
            Editor::Folder | Editor::Type => {
                let list = if editor == Editor::Type {
                    &mut cfg.filters.types
                } else {
                    &mut cfg.filters.folders
                };
                if remove {
                    list.remove(i);
                } else {
                    list.swap(i, to);
                }
            }
            Editor::Apps => {
                if remove {
                    cfg.extra.remove(i);
                } else {
                    cfg.extra.swap(i, to);
                }
            }
            _ => {}
        }) {
            return;
        }
        if editor == Editor::Site && self.managed_items() == 0 {
            self.options.site_folder = None;
        }
        self.form(None);
        let step = self.per_page();
        self.options.offset = target.min(self.managed_items().saturating_sub(1)) / step * step;
        match editor {
            Editor::Apps => self.index.scan(&self.cfg, self.h, true),
            Editor::Site => self.index.sync(&self.cfg),
            _ => self.clear_filters(),
        }
    }
    pub(super) fn add_paths(&mut self, paths: Vec<String>) {
        let mut list = self.cfg.extra.clone();
        let mut seen: HashSet<_> = list.iter().map(|s| s.to_lowercase()).collect();
        for s in paths {
            if catalog::local(&s)
                && ((catalog::supported(&s) && Path::new(&s).is_file()) || Path::new(&s).is_dir())
                && seen.insert(s.to_lowercase())
            {
                list.push(s);
            }
        }
        if list.len() == self.cfg.extra.len() {
            return self.error("可添加新的应用、快捷方式或所在目录");
        }
        if self.update(|cfg| cfg.extra = list) {
            self.notice.clear();
            self.index.scan(&self.cfg, self.h, true);
            if self.page == Page::Settings && self.options.editor == Editor::Apps {
                let step = self.per_page();
                self.options.offset = self.managed_items().saturating_sub(1) / step * step;
            }
        }
        self.arrange(false);
    }
    pub(super) fn selected_path(&mut self, path: Option<String>) {
        if let Some(path) = path {
            if self.options.editor == Editor::Folder {
                window::set(self.edits[3], &path);
                if window::text(self.edits[2]).is_empty() {
                    window::set(
                        self.edits[2],
                        Path::new(&path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&path),
                    );
                }
            } else {
                self.add_paths(vec![path]);
            }
        }
        self.focus();
    }
    fn choose_slot(&mut self, group: Slots, index: usize) {
        let items = match group {
            Slots::Summary => Metric::ALL
                .iter()
                .map(|v| (v.label().0.to_owned(), String::new()))
                .collect(),
            Slots::Tools => self
                .index
                .tools
                .iter()
                .map(|v| (v.name.clone(), v.id.clone()))
                .collect(),
        };
        self.ask(interaction::Prompt::Slot(group, index, items));
    }
    pub(super) fn slot_choice(
        &mut self,
        group: Slots,
        index: usize,
        choice: u32,
        items: Vec<(String, String)>,
    ) {
        let Some(selected) = (choice as usize).checked_sub(1) else {
            return;
        };
        fn assign<T: PartialEq>(items: &mut [T], i: usize, value: T) {
            if i >= items.len() {
                return;
            }
            if let Some(from) = items.iter().position(|v| v == &value) {
                items.swap(i, from)
            } else {
                items[i] = value
            }
        }
        match group {
            Slots::Summary => {
                if let Some(v) = Metric::ALL.get(selected) {
                    self.update(|cfg| assign(&mut cfg.summary, index, *v));
                }
            }
            Slots::Tools => {
                if let Some((_, id)) = items.get(selected) {
                    let id = id.clone();
                    self.update(|cfg| assign(&mut cfg.featured, index, id));
                }
            }
        }
        self.arrange(false);
    }
    pub(super) fn move_slot(&mut self, group: Slots, from: usize, to: usize) {
        fn shift<T>(list: &mut Vec<T>, from: usize, to: usize) {
            if from < list.len() && to < list.len() {
                let item = list.remove(from);
                list.insert(to, item);
            }
        }
        if from != to {
            self.update(|cfg| match group {
                Slots::Summary => shift(&mut cfg.summary, from, to),
                Slots::Tools => shift(&mut cfg.featured, from, to),
            });
        }
        self.arrange(false);
    }
    pub(super) fn setting(&mut self, op: Op) {
        if !matches!(op, Op::Remove(_)) {
            self.options.confirm = None;
        }
        match op {
            Op::CancelFunction => self.focus(),
            Op::Function(id) if hotkey::is_prefix(id) => self.begin_prefix(id, self.key_for(id)),
            Op::Function(id) => {
                self.options.recording = Some(id);
                self.options.highlight = None;
                self.focus();
            }
            Op::ResumeFor(seconds) => {
                self.update(|cfg| cfg.resume_seconds = seconds);
            }
            Op::NumberDelay(delta) => {
                self.update(|cfg| {
                    cfg.number_delay = if delta == 0 {
                        180
                    } else {
                        (cfg.number_delay as i32 + delta).clamp(80, 600) as u32
                    };
                });
                self.publish_focus();
            }
            Op::FilterKeys(filter) => {
                self.options.key_filter = filter;
                self.options.key_offset = 0;
                self.options.highlight = None;
            }
            Op::KeyScope(group) => self.show_key(group, None),
            Op::GoKey(line) => {
                let group = match line {
                    KeyLine::Action(id) => KeyGroup::for_action(id),
                    KeyLine::Delay => KeyGroup::Panel,
                };
                self.show_key(group, Some(line))
            }
            Op::ResetFunction(id) => return self.assign_function(id, shortcuts::default_key(id)),
            Op::ConfirmExchange => {
                if let Some(prompt) = self.options.exchange.take() {
                    return self.commit_keys(prompt.next, prompt.reset_delay);
                }
            }
            Op::ResetFunctions | Op::ResetGroup => {
                let all = op == Op::ResetFunctions;
                let group = self.options.key_group;
                let next: Vec<_> = shortcuts::all()
                    .filter(|id| all || group.ids().contains(id))
                    .map(|id| (id, shortcuts::default_key(id)))
                    .collect();
                let text = if all {
                    "恢复全部快捷键和编号延迟，包含唤出键？".into()
                } else if group == KeyGroup::Global {
                    "恢复全局快捷键，包含主面板唤出键？".into()
                } else if group == KeyGroup::Windows {
                    "恢复窗口通用键，保留各模块内部设置？".into()
                } else {
                    "恢复主面板快捷键和编号显示延迟？".into()
                };
                self.options.exchange = Some(shortcuts::Prompt {
                    text,
                    confirm: "确认恢复",
                    reset_delay: all || group == KeyGroup::Panel,
                    next,
                });
            }
            Op::Close => {
                self.dismiss(true);
                return;
            }
            Op::About(page) => {
                if self.options.section != Section::About || self.finding() {
                    self.enter_settings(Section::About, 0);
                }
                if matches!(page, AboutPage::Diagnostics(_))
                    && !matches!(self.options.about, AboutPage::Diagnostics(_))
                {
                    self.options.requests = crate::activation::recent();
                }
                self.notice.clear();
                self.options.about = page;
            }
            Op::LicenseFolder => {
                let folder = std::env::current_exe()
                    .ok()
                    .and_then(|exe| license_folder(&exe));
                let Some(path) = folder.as_ref().and_then(|dir| dir.to_str()) else {
                    return self.error("未找到许可目录，请检查程序包是否解压完整。");
                };
                self.notice.clear();
                return self.dispatch(path.to_owned(), false, None, "未能打开许可目录");
            }
            Op::BudgetUnlimited(_)
            | Op::Budget(..)
            | Op::BudgetDefault
            | Op::BudgetCancel
            | Op::BudgetApply => self.storage_action(op),
            Op::Section(section) => return self.enter_settings(section, 0),
            Op::MonitorSettings(tab) => return self.enter_settings(Section::Monitor, tab),
            Op::Edit(editor) => {
                self.options.recovery = None;
                self.recovery.close();
                if self.page != Page::Settings {
                    self.enter_settings(Section::Search, 0);
                    self.options.direct = true;
                }
                self.leave_find();
                self.options.section = if editor == Editor::Home {
                    Section::Dashboard
                } else {
                    Section::Search
                };
                self.options.editor = editor;
                self.options.site_folder = None;
                self.options.offset = 0;
                self.form(None);
                self.arrange(false);
                self.focus();
                return;
            }
            Op::SettingHit(i) => {
                if let Some(&(_, action)) = self.setting_matches().get(i) {
                    self.options.find_selected = i;
                    let prior = (
                        self.options.clone(),
                        self.monitor_tab,
                        [
                            window::text(self.edits[2]),
                            window::text(self.edits[3]),
                            window::text(self.edits[4]),
                        ],
                    );
                    self.perform(action);
                    self.find_return = Some(prior);
                }
                return;
            }
            Op::Slot(group, i) => self.choose_slot(group, i),
            Op::Columns(max, delta) => {
                self.update(|cfg| {
                    if max {
                        cfg.max_columns = (cfg.max_columns as i32 + delta)
                            .clamp(cfg.min_columns as i32, 12)
                            as usize;
                    } else {
                        cfg.min_columns = (cfg.min_columns as i32 + delta)
                            .clamp(6, cfg.max_columns as i32)
                            as usize;
                    }
                });
            }
            Op::PinRows(n) => {
                self.update(|cfg| cfg.pin_rows = n.clamp(1, 2));
            }
            Op::ToggleMetric(i) => {
                if let Some(&metric) = Metric::ALL.get(i) {
                    let existing = self.cfg.summary.iter().position(|&v| v == metric);
                    if existing.is_none() && self.cfg.summary.len() >= 6 {
                        self.error("最多显示 6 项，先取消一项或点击下方项目替换");
                    } else if existing.is_some() && self.cfg.summary.len() == 1 {
                        self.error("请保留一项，或关闭「数据摘要」隐藏整行");
                    } else {
                        self.update(|cfg| {
                            if let Some(pos) = existing {
                                cfg.summary.remove(pos);
                            } else {
                                cfg.summary.push(metric)
                            }
                        });
                    }
                }
            }
            Op::ResetHome => {
                self.update(|cfg| {
                    let default = Config::default();
                    cfg.min_columns = default.min_columns;
                    cfg.max_columns = default.max_columns;
                    cfg.pin_rows = default.pin_rows;
                    cfg.summary = default.summary;
                    cfg.show_summary = true;
                    cfg.show_recent = true;
                    cfg.show_pins = true;
                });
            }
            Op::ResetDashboard => {
                self.update(|cfg| cfg.featured = Config::default().featured);
            }
            Op::ToggleRecent => {
                self.update(|cfg| cfg.show_recent = !cfg.show_recent);
            }
            Op::TogglePins => {
                self.update(|cfg| cfg.show_pins = !cfg.show_pins);
            }
            Op::Readout => {
                self.readout.toggle(self.h, window::READY);
            }
            Op::ToggleSummary => {
                self.update(|cfg| cfg.show_summary = !cfg.show_summary);
            }
            Op::Motion(level) => {
                if self.appearance.settings().motion != level {
                    self.change_appearance(|s| s.motion = level);
                }
                return;
            }
            Op::SelectTheme(id) => return self.change_appearance(|s| s.theme = id.into()),
            Op::Appearance(page) => return self.open_appearance(page),
            Op::ModulePage(page) => self.options.module_page = page,
            Op::ThemePage(page) => self.options.find_selected = page * THEMES_PER_PAGE,
            Op::ClearThemeSearch => {
                self.leave_find();
                self.highlight_current_theme()
            }
            Op::FollowTheme(m, follow) => return self.change_appearance(|s| s.follow(m, follow)),
            Op::PinTheme(m, id) => {
                return self.change_appearance(|s| {
                    let mut p = s.policy(m);
                    p.mode = space_theme::Mode::Fixed(id.into());
                    s.set(m, p);
                })
            }
            Op::PaperMode(m, scope) => {
                if scope.is_none() {
                    self.leave_find();
                }
                return self.change_appearance(|s| {
                    let mut p = s.policy(m);
                    if let Some(scope) = scope {
                        p.scope = scope;
                        if p.mode == space_theme::Mode::Native {
                            p.mode = space_theme::Mode::Follow
                        }
                    } else {
                        p.mode = space_theme::Mode::Native
                    }
                    s.set(m, p);
                });
            }
            Op::ResetAppearance(m) => {
                self.leave_find();
                return self.change_appearance(|s| s.reset(m));
            }
            Op::Step(limit, delta) => {
                self.update(|cfg| limit.step(cfg, delta));
            }
            Op::Reindex => self.index.scan(&self.cfg, self.h, true),
            Op::Keyboard => self.ask(interaction::Prompt::Keyboard),
            Op::Add(is_dir) => self.ask(interaction::Prompt::Browse(is_dir)),
            Op::Manage(i) | Op::Remove(i) | Op::Up(i) | Op::Down(i) => self.manage(op, i),
            Op::SiteFilter(index) => self.filter_sites(index),
            Op::SiteMenu(menu) => self.site_menu(menu),
            Op::Commit => self.commit_form(),
            Op::ClearForm => {
                self.form(None);
                self.focus();
            }
            _ => {}
        }
        self.arrange(false);
    }
}

/// Only resolve the license directory when the user asks to open it.
fn license_folder(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent()?.to_path_buf();
    let parts: &[&str] = if space_storage::install::root_for(exe).is_some() {
        &["Modules", "Shared", "licenses", "SpaceTome"]
    } else {
        &["licenses", "SpaceTome"]
    };
    for part in parts {
        dir.push(part);
        space_storage::checked_dir(&dir).ok()?;
    }
    Some(dir)
}

#[test]
fn license_folder_respects_package_layout_and_never_creates_missing_files() {
    let root = std::env::temp_dir().join(space_platform::random_id().unwrap());
    std::fs::create_dir(&root).unwrap();
    let exe = root.join("SpaceTome.exe");
    let trial = root.join("licenses/SpaceTome");
    let installed = root.join("Modules/Shared/licenses/SpaceTome");
    assert_eq!(license_folder(&exe), None);
    assert!(!trial.exists());
    std::fs::create_dir_all(&trial).unwrap();
    assert_eq!(license_folder(&exe), Some(trial));
    std::fs::create_dir(root.join("Modules")).unwrap();
    assert_eq!(license_folder(&exe), None);
    std::fs::create_dir_all(&installed).unwrap();
    assert_eq!(license_folder(&exe), Some(installed));
    std::fs::remove_dir_all(root).unwrap();
}
