use super::*;
use settings::{FILTER_TABS, SECTIONS};
use space_core::grouped;
mod appearance;
mod backups;
mod data;
mod forms;
mod home;
mod keys;

impl Painter<'_> {
    pub(super) fn options(&mut self) {
        let s = self.state;
        let p = self.p;
        let muted = p.soft;
        let applying = s.recovery.applying();
        if p.tactile() {
            self.c.surface(Box2(235, 73, 630, 1), p.line, 0);
            self.c.overlay(Box2(201, 12, 14, 696), 0x834916, 6, 0.09);
            self.c.overlay(Box2(209, 12, 5, 696), 0x64331c, 2, 0.15);
            for y in [49, 137, 225, 313, 405, 493, 581, 669] {
                self.c.ring(211, y);
            }
        } else if !p.continuous() {
            self.c.surface(Box2(212, 0, 686, 725), p.settings, 0);
            self.c.surface(Box2(212, 0, 685, 73), p.bar, 0);
        }
        if !p.tactile() {
            self.c.surface(Box2(212, 73, 685, 1), p.line, 0);
            self.c.surface(Box2(211, 0, 1, 725), p.line, 0);
        }
        if !applying {
            self.icon_button(Box2(12, 17, 43, 40), Op::Back, "back", 22);
        }
        if p.tactile() {
            self.c.keycap(Box2(56, 22, 30, 30), Finish::Teal, 8);
        } else {
            self.c.surface(Box2(56, 22, 30, 30), p.strong, 8);
        }
        glyph(&self.c, Box2(59, 25, 24, 24), "s", p.on_accent());
        self.text(Box2(95, 16, 103, 42), "SpaceTome", 17, p.ink, true, false);
        self.text(Box2(240, 16, 90, 42), "设置", 20, p.ink, true, false);
        if self.p.art == space_theme::Art::Hills {
            mountains(&self.c, Box2(320, 7, 252, 60));
        }
        if !applying {
            self.field(Box2(597, 19, 227, 37));
            if s.pinned {
                pin(&self.c, self.p, 618, 37, 0.9, true, false);
            } else {
                glyph(&self.c, Box2(609, 28, 18, 18), "search", p.soft);
            }
            self.icon_button(Box2(839, 19, 40, 37), Op::Close, "close", 18);
        }
        let mut y = 83;
        for (i, (section, name, _, icon)) in SECTIONS.into_iter().enumerate() {
            let group = match section {
                Section::Dashboard => Some("基础设置"),
                Section::Control => Some("功能模块"),
                Section::Data => Some("系统"),
                _ => None,
            };
            if let Some(group) = group {
                self.text(Box2(30, y + 2, 94, 31), group, 13, muted, true, false);
                self.c
                    .surface(Box2(134, y + 18, 48, 1), art::blend(p.line, p.rim, 0.26), 0);
                y += 34;
            }
            let active = !s.finding() && section == s.options.section;
            let r = Box2(14, y, 184, 40);
            let hot = !applying && self.area(r, Op::Section(section));
            let item = Box2(14, y + 1, 184, 37);
            if p.tactile() {
                let paper = Finish::index(i);
                let offset = if active { 9 } else { 14 };
                if active || hot {
                    self.c
                        .keycap(item, if active { Finish::Mint } else { Finish::Ivory }, 6);
                }
                self.c.plate(
                    Box2(offset - 4, y + 5, 16, 30),
                    paper,
                    art::blend(paper, 0x81532a, 0.17),
                    5,
                );
                self.c.surface(Box2(offset - 1, y + 7, 11, 1), 0xffefcb, 0);
            } else if active {
                self.c.surface(item, p.selected, 9);
                self.c.surface(Box2(15, y + 11, 3, 17), p.accent, 1);
            } else if hot {
                self.c.surface(item, p.hover, 9);
            }
            let color = if active {
                p.strong
            } else if applying {
                muted
            } else {
                p.ink
            };
            glyph(
                &self.c,
                Box2(31, y + 10, 20, 20),
                icon,
                if active { color } else { muted },
            );
            self.text(Box2(61, y, 126, 40), name, 15, color, active, false);
            y += 40;
        }
        if s.finding() {
            self.title("设置搜索");
            let matches = s.setting_matches();
            if matches.is_empty() {
                self.note(164, "没有找到对应的设置");
                return;
            }
            let start = s.options.offset;
            let limit = s.per_page();
            let count = matches.len();
            self.card(149, (count.saturating_sub(start).min(limit) * 51) as i32);
            for (i, (label, op)) in matches.into_iter().skip(start).take(limit).enumerate() {
                let hint = match op {
                    Op::GoKey(KeyLine::Action(id)) => s.key_for(id).label(),
                    Op::GoKey(KeyLine::Delay) => format!("{} 毫秒", grouped(s.cfg.number_delay)),
                    _ => String::new(),
                };
                self.row(149 + 51 * i as i32, label, &hint, Op::SettingHit(start + i));
            }
            self.pager(670, count, start, limit);
        } else if s.options.editor != Editor::None {
            self.form_page();
        } else {
            let name = SECTIONS
                .iter()
                .find(|sct| sct.0 == s.options.section)
                .map_or("", |a| a.1);
            if s.native_target().is_none() && s.options.section != Section::About {
                if s.options.section == Section::Appearance {
                    match s.options.appearance {
                        AppearancePage::Choose(m) => {
                            self.title(&space_theme::descriptor(m).map_or_else(
                                || "选择全局主题".into(),
                                |d| format!("{}外观", d.name),
                            ))
                        }
                        _ => self.title(name),
                    }
                } else {
                    self.title(name)
                }
            }
            if s.options.section == Section::Search {
                self.search_options();
            } else {
                self.section(s.options.section);
            }
        }
    }
    fn checkbox(&mut self, check: Box2, checked: bool) {
        let p = self.p;
        if checked {
            if p.tactile() {
                self.c.finish(check, Finish::Teal, 4);
            } else {
                self.c.surface(check, p.strong, 4);
            }
            self.text(check, "✓", 12, p.on_accent(), true, true);
        } else if p.tactile() {
            self.c.finish(check, Finish::Inset, 4);
        } else {
            self.c.plate(check, p.field, p.rim, 4);
        }
    }
    fn segment(&self, r: Box2, selected: bool, hot: bool, radius: i32) {
        if self.p.tactile() {
            self.c.press_key(r, selected, hot, radius);
        } else if selected || hot {
            self.c.surface(
                r,
                if selected {
                    self.p.selected
                } else {
                    self.p.hover
                },
                radius,
            );
        }
    }
    fn choice(&mut self, r: Box2, label: &str, on: bool, op: Op) {
        self.choice_plate(r, on, op);
        let p = self.p;
        self.text(r, label, 15, if on { p.strong } else { p.ink }, on, true);
    }
    fn choice_plate(&mut self, r: Box2, on: bool, op: Op) {
        let hot = self.area(r, op);
        let p = self.p;
        if p.tactile() {
            self.c.press_key(r, on, hot, 9);
        } else {
            self.c.plate(
                r,
                if on {
                    p.selected
                } else if hot {
                    p.hover
                } else {
                    p.card
                },
                if on { p.strong } else { p.line },
                9,
            );
        }
    }
    fn field(&self, r: Box2) {
        if self.p.tactile() {
            self.c.finish(r, Finish::Inset, 9);
            self.c
                .surface(Box2(r.0 + 2, r.1 + 3, r.2 - 4, r.3 - 5), self.p.field, 8);
        } else {
            self.c.plate(r, self.p.field, self.p.rim, 9);
        }
    }
    fn elevate(&self, r: Box2, radius: i32) {
        if self.p.continuous() {
            return;
        }
        let Box2(x, y, w, h) = r;
        if self.p.tactile() {
            self.c
                .overlay(Box2(x + 1, y + 3, w, h), 0x7c4c26, radius, 0.16);
            self.c
                .plate(Box2(x, y + 2, w, h), 0xe8cb9e, 0xd5b58c, radius);
            return;
        }
        if self.p.dark {
            self.c
                .surface(Box2(x + 1, y + 2, w - 2, h), 0x202634, radius);
            return;
        }
        self.c.surface(
            Box2(x + 1, y + 3, w - 2, h),
            art::blend(self.p.settings, self.p.ink, 0.038),
            radius,
        );
        self.c.surface(
            Box2(x, y + 1, w, h),
            art::blend(self.p.settings, self.p.ink, 0.072),
            radius,
        );
    }
    fn sheet(&self, r: Box2, radius: i32) {
        self.elevate(r, radius);
        self.group(r, false, self.p.line, radius);
    }
    fn card(&self, y: i32, h: i32) {
        self.sheet(Box2(240, y, 626, h), 13);
        for i in 1..h / 51 {
            self.c
                .surface(Box2(257, y + 51 * i, 592, 1), self.p.line, 0);
        }
    }
    fn title(&mut self, name: &str) {
        self.text(Box2(240, 86, 469, 42), name, 23, self.p.ink, true, false);
    }
    fn caption(&mut self, y: i32, name: &str) {
        self.c.surface(Box2(241, y + 8, 4, 14), self.p.accent, 2);
        self.text(Box2(254, y, 420, 30), name, 14, self.p.strong, true, false);
    }
    fn note(&mut self, y: i32, message: &str) {
        self.label(Box2(241, y, 625, 37), message, 14, self.p.soft);
    }
    fn row(&mut self, y: i32, key: &str, hint: &str, op: Op) {
        let r = Box2(244, y + 3, 618, 45);
        let hot = self.area(r, op);
        if op == Op::SettingHit(self.state.options.find_selected) {
            self.c.surface(r, self.p.selected, 8);
        } else if hot {
            self.c.surface(r, self.p.hover, 8);
        }
        self.label(Box2(257, y, 235, 51), key, 15, self.p.ink);
        if hint.contains(" + ") {
            self.keycaps(815, y + 25, hint, hot);
        } else {
            self.right(Box2(504, y, 314, 51), hint, 14, self.p.soft);
        }
        glyph(&self.c, Box2(834, y + 18, 15, 15), "next", self.p.soft);
    }
    fn switch(&mut self, y: i32, key: &str, hint: &str, on: bool, op: Op) {
        self.toggle(Box2(247, y + 4, 607, 43), on, op);
        self.label(Box2(257, y, 315, 51), key, 15, self.p.ink);
        self.right(Box2(584, y, 208, 51), hint, 14, self.p.soft);
    }
    fn value(&mut self, y: i32, name: &str, value: &str) {
        self.label(Box2(257, y, 228, 51), name, 15, self.p.ink);
        if value.contains(" + ") {
            self.keycaps(848, y + 25, value, false);
        } else {
            self.right(Box2(497, y, 351, 51), value, 15, self.p.soft);
        }
    }
    fn search_options(&mut self) {
        let cfg = &self.state.cfg;
        self.caption(142, "搜索操作");
        self.card(180, 102);
        self.row(
            180,
            "管理搜索和筛选快捷键",
            "修改键位",
            Op::KeyScope(KeyGroup::Panel),
        );
        self.row(
            231,
            "按序号打开结果",
            &self.state.key_for(hotkey::RESULTS).label(),
            Op::GoKey(KeyLine::Action(hotkey::RESULTS)),
        );
        self.caption(324, "显示数量");
        self.label(
            Box2(377, 324, 473, 30),
            "每页最多 10 条，使用数字直选时第 10 条对应 0",
            13,
            self.p.soft,
        );
        self.card(356, 153);
        let mut limits = [SearchLimit::Apps, SearchLimit::Files, SearchLimit::History];
        // Exercise a different visual order only in the private launcher fixture.
        if space_storage::isolated_station()
            && std::env::var_os("SPACE_TEST_HISTORY_FIRST").is_some()
        {
            limits.rotate_right(1);
        }
        for (i, limit) in limits.into_iter().enumerate() {
            let (name, n) = limit.display(cfg);
            let y = 356 + 51 * i as i32;
            self.label(Box2(257, y, 309, 51), name, 15, self.p.ink);
            self.field(Box2(746, y + 10, 103, 31));
            self.button(Box2(747, y + 11, 32, 29), "−", Op::Step(limit, -1));
            self.button(Box2(816, y + 11, 32, 29), "+", Op::Step(limit, 1));
            self.c.surface(Box2(779, y + 11, 37, 29), self.p.card, 0);
            self.center(Box2(779, y + 10, 37, 31), &grouped(n), 14, self.p.ink);
        }
        self.caption(518, "搜索来源");
        self.card(550, 153);
        let sites = match cfg.sites.len() {
            0 => "添加名称和网址".into(),
            1 => cfg.sites[0].name.clone(),
            n => format!(
                "{} 个网页   ·   {} 个文件夹",
                grouped(n),
                grouped(
                    sites::folders(&cfg.sites)
                        .iter()
                        .filter(|f| !f.is_empty())
                        .count()
                )
            ),
        };
        for (i, (kind, name, value, editor)) in [
            (
                "grid",
                "应用来源",
                "开始菜单、桌面和自定义目录",
                Editor::Apps,
            ),
            ("world", "网页直达", sites.as_str(), Editor::Site),
            (
                "folder",
                "Everything 筛选",
                "文件类型和常用文件夹",
                Editor::Type,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 550 + 51 * i as i32;
            self.row(y, "", value, Op::Edit(editor));
            glyph(&self.c, Box2(258, y + 17, 17, 17), kind, self.p.accent);
            self.label(Box2(287, y, 207, 51), name, 15, self.p.ink);
        }
    }
    fn panel_settings(&mut self) {
        let s = self.state;
        let p = self.p;
        self.caption(133, "运行状态");
        self.card(165, 102);
        let paused = crate::space_input::paused();
        for (i, (name, icon, on, status, page)) in [
            ("键迹", "bars", !paused, "正在记录", Section::Input),
            ("键控", "control", !disabled(), "已开启", Section::Control),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 165 + i as i32 * 51;
            let r = Box2(244, y + 3, if i == 0 && !paused { 483 } else { 618 }, 45);
            if self.area(r, Op::Section(page)) {
                self.c.surface(r, p.hover, 8);
            }
            glyph(&self.c, Box2(259, y + 15, 20, 20), icon, p.accent);
            self.label(Box2(292, y, 92, 51), name, 15, p.ink);
            let col = if on { p.accent } else { p.warning(0xa96528) };
            self.c.surface(Box2(394, y + 22, 8, 8), col, 4);
            self.label(
                Box2(414, y, 143, 51),
                if on { status } else { "已暂停" },
                14,
                p.soft,
            );
            glyph(
                &self.c,
                Box2(r.0 + r.2 - 28, y + 18, 15, 15),
                "next",
                p.soft,
            );
        }
        if !paused {
            self.button(
                Box2(744, 173, 113, 35),
                "保存统计",
                Op::Command(view::SAVE_STATS),
            );
        }
        self.caption(290, "首页与唤出");
        self.card(326, 153);
        let grid = s.layout();
        self.row(
            326,
            "首页布局",
            &format!(
                "{}～{} 列 · 当前 {} 列 · {} · {}",
                s.cfg.min_columns,
                s.cfg.max_columns,
                grid.cols,
                if grid.rows == 0 {
                    "无固定项".into()
                } else {
                    format!("固定 {} 排", grid.rows)
                },
                if s.cfg.show_summary {
                    format!("摘要 {} 项", s.cfg.summary.len())
                } else {
                    "摘要已隐藏".into()
                }
            ),
            Op::Edit(Editor::Home),
        );
        self.row(
            377,
            "主面板快捷键",
            "数字直选、导航与搜索",
            Op::KeyScope(KeyGroup::Panel),
        );
        self.label(Box2(257, 428, 172, 51), "恢复上次页面", 15, p.ink);
        self.field(Box2(430, 435, 420, 37));
        let mut duration = None;
        for (i, (seconds, label)) in resume::DURATIONS.into_iter().enumerate() {
            let rect = Box2(433 + 83 * i as i32, 438, 82, 31);
            let selected = seconds == s.cfg.resume_seconds;
            if selected && seconds > 0 {
                duration = Some(label);
            }
            let hover = self.area(rect, Op::ResumeFor(seconds));
            self.segment(rect, selected, hover, 7);
            self.text(
                rect,
                label,
                14,
                if selected { p.strong } else { p.ink },
                selected,
                true,
            );
        }
        let shortcut = s.cfg.hotkey.label();
        let hint = if let Some(time) = duration {
            format!("收起后 {time}内按 {shortcut} 可回到原处。启动项目后，下次从首页开始。")
        } else {
            format!("每次按 {shortcut} 唤出时，都从快捷首页开始。")
        };
        self.note(483, &hint);
        let y = 530;
        self.caption(y, "概览中的常用工具");
        self.slots(Slots::Tools, y + 36, 4);
        self.label(
            Box2(241, y + 131, 443, 34),
            "点击更换项目，左右拖动排序",
            14,
            p.soft,
        );
        self.button(
            Box2(705, y + 129, 161, 39),
            "恢复默认工具",
            Op::ResetDashboard,
        );
    }
    fn slots(&mut self, group: Slots, y: i32, count: usize) {
        let s = self.state;
        let p = self.p;
        let step = 634 / count as i32;
        for i in 0..count {
            let x = 240 + i as i32 * step;
            let r = Box2(x, y, step - 8, 84);
            let moving = s.drag && matches!(s.down,Some((Op::Slot(kind,_),_,_))if kind==group);
            let dest = moving && s.drop_at.is_some_and(|d| d.0 == i);
            let hot = self.area(r, Op::Slot(group, i));
            let bg = if dest {
                p.selected
            } else if hot {
                p.hover
            } else {
                p.card
            };
            self.elevate(r, 12);
            self.c.plate(
                r,
                bg,
                if dest {
                    p.accent
                } else if hot {
                    p.rim
                } else {
                    p.line
                },
                12,
            );
            let center = x + (step - 8) / 2;
            let name = if group == Slots::Summary {
                let (name, kind) = s.cfg.summary[i].label();
                glyph(&self.c, Box2(center - 11, y + 13, 22, 22), kind, p.accent);
                name
            } else if let Some(row) = s.index.lookup.get(&s.cfg.featured[i]) {
                if p.tactile() {
                    desk::art::sprite(
                        &self.c,
                        desk::art::Art::tool(&row.id),
                        Box2(center - 18, y + 6, 36, 35),
                        -4,
                        3,
                    );
                } else {
                    self.icon(row, Box2(center - 14, y + 10, 28, 28), bg);
                }
                if p.tactile() {
                    table::tool_label(row)
                } else if matches!(row.source, Source::Tool(frame::HELP_ACTION)) {
                    "操作表"
                } else {
                    row.name.as_str()
                }
            } else {
                "点击选择"
            };
            self.center(Box2(x + 6, y + 41, step - 20, 31), name, 15, p.ink);
            for dx in [9, 13] {
                for dy in [10, 14, 18] {
                    self.c.surface(Box2(x + dx, y + dy, 2, 2), p.rim, 1);
                }
            }
        }
    }
    fn native_options(&mut self, section: Section) {
        let s = self.state;
        let p = self.p;
        let x = 651;
        self.c.surface(Box2(639, 99, 1, 576), p.line, 0);
        if let Some((page, _)) = s.native_target() {
            if editor::draft(page) {
                self.label(
                    Box2(x, 625, 212, 29),
                    "有尚未保存的改动",
                    14,
                    p.warning(0x99642a),
                );
                self.label(Box2(x, 652, 212, 29), "切换页面时保留草稿", 13, p.soft);
            }
        }
        if section == Section::Appearance {
            self.typography_aside(x);
            return;
        }
        self.text(Box2(x, 94, 214, 36), "任务栏读数", 16, p.ink, true, false);
        let state = &s.readout;
        self.c.plate(Box2(x, 145, 215, 129), p.card, p.line, 12);
        if let Some(hidden) = state.hidden {
            self.toggle(Box2(x + 4, 150, 207, 45), !hidden, Op::Readout);
            self.label(Box2(x + 13, 149, 142, 46), "显示任务栏读数", 14, p.ink);
        } else {
            self.button(Box2(x + 6, 150, 203, 45), "重新读取显示状态", Op::Readout);
        }
        self.c.surface(Box2(x + 13, 199, 189, 1), p.line, 0);
        self.label(Box2(x + 13, 205, 189, 30), &state.description(), 13, p.soft);
        self.label(Box2(x + 13, 233, 189, 29), "隐藏读数时继续采样", 13, p.soft);
        self.text(Box2(x, 300, 215, 36), "查看机况", 16, p.ink, true, false);
        for (i, (title, op, icon)) in [
            ("实时机况", Op::Tab(Tab::Monitor), "monitor"),
            ("应用网络", Op::Command(view::APP_NETWORK), "network"),
            ("流量历史", Op::Command(view::APP_HISTORY), "history"),
            ("机况统计", Op::Command(view::MONITOR), "bars"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Box2(x, 345 + 59 * i as i32, 215, 50);
            let hot = self.area(r, op);
            self.c.surface(r, if hot { p.hover } else { p.card }, 10);
            glyph(&self.c, Box2(x + 14, r.1 + 16, 18, 18), icon, p.accent);
            self.label(Box2(x + 44, r.1, 136, 50), title, 15, p.ink);
            glyph(&self.c, Box2(x + 183, r.1 + 17, 16, 16), "next", p.soft);
        }
    }
    fn diagnostics(&mut self, page: usize) {
        const PAGE: usize = 8;
        let p = self.p;
        let rows = &self.state.options.requests;
        self.caption(130, "唤出诊断");
        self.button(
            Box2(738, 120, 110, 36),
            "返回关于",
            Op::About(AboutPage::Overview),
        );
        self.label(
            Box2(249, 163, 610, 28),
            "仅保留本次运行最近 32 次请求，退出后清空。耗时单位为毫秒。",
            14,
            p.soft,
        );
        self.sheet(Box2(240, 205, 626, 366), 13);
        let fields = [
            (254, 82),
            (340, 58),
            (400, 186),
            (590, 104),
            (700, 65),
            (774, 78),
        ];
        for ((x, w), key) in
            fields
                .into_iter()
                .zip(["时间", "窗口", "唤出结果", "收起", "排队", "总耗时"])
        {
            self.label(Box2(x, 210, w, 33), key, 14, p.soft);
        }
        if rows.is_empty() {
            self.label(Box2(258, 261, 520, 32), "还没有收到唤出请求", 15, p.soft);
        }
        for (i, entry) in rows.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let y = 246 + i as i32 * 40;
            self.c.surface(Box2(256, y, 592, 1), p.line, 0);
            let values = [
                entry.age(),
                entry.name.into(),
                entry.result.into(),
                entry.close.into(),
                entry.wait.map_or_else(|| "—".into(), grouped),
                grouped(entry.total),
            ];
            for ((x, w), value) in fields.into_iter().zip(values) {
                self.label(Box2(x, y + 3, w, 34), &value, 14, p.ink);
            }
        }
        self.label(
            Box2(250, 590, 240, 32),
            &format!(
                "第 {} 页 · 共 {} 条",
                grouped(page + 1),
                grouped(rows.len())
            ),
            14,
            p.soft,
        );
        if page > 0 {
            self.button(
                Box2(644, 588, 94, 36),
                "上一页",
                Op::About(AboutPage::Diagnostics(page - 1)),
            );
        }
        if rows.len() > (page + 1) * PAGE {
            self.button(
                Box2(754, 588, 94, 36),
                "下一页",
                Op::About(AboutPage::Diagnostics(page + 1)),
            );
        }
    }
    fn credits(&mut self) {
        let p = self.p;
        self.title("开源许可与致谢");
        self.button(
            Box2(738, 88, 110, 36),
            "返回关于",
            Op::About(AboutPage::Overview),
        );
        self.caption(148, "SpaceTome  ·  GPL-3.0-only");
        self.note(
            181,
            "你可以使用、研究、修改和再分发本程序。分发时请遵守 GPL 第 3 版。",
        );
        self.note(212, "NVIDIA NVML 适用有限的链接例外。");
        self.caption(270, "感谢开源社区");
        self.note(
            303,
            "剪藏的采集、格式识别与窗口收起逻辑移植自 QcClip，取色器借鉴了 JFLib。",
        );
        self.note(
            334,
            "感谢 Rust、SQLite、Three.js、Twemoji 和其他项目的贡献者。",
        );
        self.caption(392, "品牌与再分发");
        self.note(
            425,
            "欢迎注明作品基于 SpaceTome。发布修改版时，请标明改动和维护者。",
        );
        self.note(
            456,
            "第三方网站标志仅用于识别链接目标，相关权利归各自权利人。",
        );
        self.sheet(Box2(240, 522, 626, 110), 14);
        self.text(
            Box2(258, 536, 390, 32),
            "许可原文、第三方清单与品牌说明",
            16,
            p.ink,
            true,
            false,
        );
        self.label(
            Box2(258, 573, 430, 34),
            "源码下载地址与构建说明见 SOURCE.txt。",
            14,
            p.soft,
        );
        self.primary(Box2(700, 556, 143, 40), "打开许可目录", Op::LicenseFolder);
        if !self.state.notice.is_empty() {
            self.note(643, &self.state.notice);
        }
    }
    fn about(&mut self) {
        match self.state.options.about {
            AboutPage::Credits => return self.credits(),
            AboutPage::Diagnostics(page) => return self.diagnostics(page),
            AboutPage::Overview => {}
        }
        let p = self.p;
        self.button(
            Box2(568, 165, 157, 36),
            "开源许可与致谢 ›",
            Op::About(AboutPage::Credits),
        );
        self.button(
            Box2(737, 165, 113, 36),
            "唤出诊断",
            Op::About(AboutPage::Diagnostics(0)),
        );
        self.c.surface(Box2(252, 126, 66, 66), 0x155149, 14);
        glyph(&self.c, Box2(259, 133, 52, 52), "s", 0xedfaf8);
        self.text(
            Box2(339, 117, 335, 48),
            "SpaceTome · 方寸之书",
            26,
            p.ink,
            true,
            false,
        );
        self.right(
            Box2(675, 122, 175, 38),
            concat!("版本 ", env!("CARGO_PKG_VERSION")),
            14,
            p.soft,
        );
        self.label(
            Box2(340, 164, 220, 34),
            "记录操作，展示你的生活。",
            14,
            p.soft,
        );

        for (i, (icon, title, first, second)) in [
            (
                "grid",
                "桌面工具",
                "在主面板搜索应用、文件和网页，进入概览查看今天的输入和机况。",
                "用便笺记下想法，从剪藏调用常用内容，用窗序恢复窗口布局。",
            ),
            (
                "bars",
                "迹录",
                "按天回看写作字数、键鼠活动和网络流量。",
                "对照不同时段的输入曲线，看看自己通常在哪几个小时写得最多。",
            ),
            (
                "database",
                "本地数据",
                "设置、便笺和统计记录保存在本机的 Profile 目录。",
                "键迹按小时汇总按键次数，不保存逐键输入的顺序。",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 232 + i as i32 * 148;
            self.c.surface(Box2(252, y, 598, 1), p.line, 0);
            glyph(&self.c, Box2(253, y + 30, 22, 22), icon, p.accent);
            self.text(Box2(289, y + 23, 540, 36), title, 17, p.ink, true, false);
            self.label(Box2(289, y + 62, 572, 32), first, 15, p.soft);
            self.label(Box2(289, y + 94, 572, 32), second, 15, p.soft);
        }
    }
    fn module_entry(&mut self, id: u16, icon: &str, action: &str, note: &str) {
        let p = self.p;
        let r = Box2(240, 146, 626, 120);
        self.sheet(r, 16);
        self.c.surface(Box2(262, 171, 70, 70), p.even, 19);
        glyph(&self.c, Box2(279, 188, 36, 36), icon, p.strong);
        self.text(Box2(354, 171, 308, 33), action, 18, p.ink, true, false);
        self.label(Box2(354, 207, 370, 34), note, 14, p.soft);
        self.primary(Box2(740, 187, 101, 38), "打开", Op::Command(id));
    }
    fn section(&mut self, section: Section) {
        let s = self.state;
        match section {
            Section::Appearance => match s.options.appearance {
                AppearancePage::Overview => self.appearance_home(),
                AppearancePage::Typography => self.native_options(section),
                AppearancePage::Choose(m) => self.choose_appearance(m),
            },
            Section::Monitor => self.native_options(section),
            Section::Dashboard => self.panel_settings(),
            Section::Keys => self.function_keys(),
            Section::Control => {
                self.caption(132, "空格组合键");
                self.card(163, 51);
                self.switch(
                    163,
                    "启用键控",
                    "仅本次运行",
                    !disabled(),
                    Op::Command(view::PAUSE),
                );
                self.note(
                    222,
                    "暂停后，空格组合键与键盘增强停用。键迹和普通全局快捷键不受影响。",
                );
                self.caption(285, "输入方式");
                let split = crate::view::MODEL.with(|m| m.borrow().modes.split);
                self.right(
                    Box2(405, 285, 455, 30),
                    "更改配列后，请重新加载迹录网页",
                    13,
                    self.p.soft,
                );
                self.card(316, if split { 153 } else { 102 });
                let [(id, name, on), (third, candidate, enabled)] = mode_commands();
                self.switch(316, name, "光标默认按词移动", on, Op::Command(id));
                // Keep this target fixed while the optional switch enters or leaves.
                self.row(
                    367,
                    "键盘配列",
                    if split {
                        "已导入双空格配列 · 更换或恢复"
                    } else {
                        "标准 108 键 · 导入配列"
                    },
                    Op::Keyboard,
                );
                if split {
                    self.switch(
                        418,
                        candidate,
                        "候选可见时单按右空格",
                        enabled,
                        Op::Command(third),
                    );
                } else {
                    self.note(425, "导入配列只改变按键识别方式，不会修改键盘固件。");
                }
                self.caption(494, "按键与操作");
                self.card(525, 102);
                self.row(
                    525,
                    "操作表",
                    "光标、编辑与成对符号",
                    Op::Command(frame::HELP_ACTION),
                );
                self.row(
                    576,
                    "快捷键",
                    "修改全局组合键",
                    Op::KeyScope(KeyGroup::Global),
                );
            }
            Section::Snippets => {
                self.caption(132, "历史与文匣");
                self.card(163, 204);
                for (i, id) in [
                    catalog::CLIP,
                    catalog::SNIPPETS,
                    catalog::NEW_SNIPPET,
                    catalog::FAVORITES,
                ]
                .into_iter()
                .enumerate()
                {
                    self.row(
                        163 + i as i32 * 51,
                        if id == catalog::CLIP {
                            "打开剪藏"
                        } else {
                            crate::commands::title(id)
                        },
                        catalog::shortcut(id).as_deref().unwrap_or(""),
                        Op::Command(id),
                    );
                }
                self.caption(389, "偏好与快捷键");
                self.card(420, 153);
                self.row(
                    420,
                    "剪藏设置",
                    "记录、字号与应用范围",
                    Op::Command(catalog::SNIPPET_PREFS),
                );
                self.row(
                    471,
                    "剪藏快捷键",
                    "历史、独立存储、表情、符号和颜文字",
                    Op::Command(catalog::CLIP_KEYS),
                );
                self.row(
                    522,
                    "文匣唤出键",
                    "全局快捷键",
                    Op::GoKey(KeyLine::Action(50)),
                );
                self.note(
                    588,
                    "在主面板中搜索文匣标签，即可直达该分类。正文仅在剪藏中搜索。",
                );
            }
            Section::Input => {
                self.caption(132, "键迹");
                self.card(163, 153);
                self.row(163, "今日与累计", "查看分时曲线", Op::Tab(Tab::Today));
                if crate::space_input::paused() {
                    self.value(214, "保存统计", "请先恢复键迹");
                } else {
                    self.row(214, "保存统计", "", Op::Command(view::SAVE_STATS));
                }
                self.switch(
                    265,
                    "键迹记录",
                    "独立记录键盘与鼠标活动",
                    !crate::space_input::paused(),
                    Op::Command(view::KEY_PAUSE),
                );
                self.caption(345, "迹录");
                self.card(376, 153);
                self.row(
                    376,
                    "查看完整迹录",
                    &catalog::shortcut(frame::JILU_ACTION).unwrap_or_default(),
                    Op::Command(frame::JILU_ACTION),
                );
                self.row(427, "键盘与鼠标", "", Op::Command(view::KEY_VIEW));
                self.row(478, "每日写作", "查看或录入", Op::Command(catalog::WRITING));
            }
            Section::Sound | Section::Notes | Section::Layout => {
                let (id, icon, action, note) = match section {
                    Section::Sound => (
                        catalog::MIXER,
                        "mix",
                        "播放设备与音量",
                        "切换播放设备，分别调整应用音量。",
                    ),
                    Section::Notes => (
                        frame::SPACE_NOTES_ACTION,
                        "note",
                        "随手记事",
                        "在便笺里设置字体、纸张和分栏。",
                    ),
                    _ => (
                        frame::SPACE_LAYOUT_ACTION,
                        "layout",
                        "布局方案",
                        "调整窗口位置，为常用应用设置自动归位。",
                    ),
                };
                self.module_entry(id, icon, action, note);
                self.caption(294, "主面板入口");
                self.card(329, 102);
                self.switch(
                    329,
                    "固定到首页",
                    "显示在「已固定」中",
                    s.tool(id).is_some_and(|item| s.cfg.pins.contains(&item.id)),
                    Op::Pin(id),
                );
                self.row(
                    380,
                    "唤出快捷键",
                    &s.key_for(id as u8).label(),
                    Op::GoKey(KeyLine::Action(id as u8)),
                );
                if section == Section::Sound {
                    self.caption(461, "声音与窗口");
                    self.card(496, 102);
                    self.row(
                        496,
                        "暂停自动收起",
                        &s.cfg.pin_hotkey.label(),
                        Op::GoKey(KeyLine::Action(hotkey::PIN)),
                    );
                    self.row(
                        547,
                        "声音活动",
                        "记录设置和历史",
                        Op::Command(catalog::SOUND_HISTORY),
                    );
                }
            }
            Section::Data => self.data_options(),
            Section::About => self.about(),
            Section::Search => {}
        }
    }
}
