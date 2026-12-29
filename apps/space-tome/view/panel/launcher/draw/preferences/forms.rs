use super::*;

impl Painter<'_> {
    pub(super) fn form_page(&mut self) {
        let s = self.state;
        let editor = s.options.editor;
        let title = match editor {
            Editor::Home => "首页布局",
            Editor::Site => "网页直达",
            Editor::Apps => "应用来源",
            Editor::Alias => "搜索别名",

            _ => "Everything 筛选",
        };
        self.title(title);
        self.button(Box2(732, 90, 133, 34), "返回上一级  ›", Op::Back);
        if matches!(editor, Editor::Type | Editor::Folder | Editor::Filters) {
            for (i, (page, name)) in FILTER_TABS.into_iter().enumerate() {
                let r = Box2(239 + i as i32 * 144, 137, 132, 36);
                let selected = editor == page;
                let hot = self.area(r, Op::Edit(page));
                if hot || selected {
                    self.c.surface(
                        r,
                        if selected {
                            self.p.selected
                        } else {
                            self.p.hover
                        },
                        8,
                    );
                }
                self.text(r, name, 15, self.p.strong, selected, true);
            }
        }
        match editor {
            Editor::Apps => {
                self.note(
                    133,
                    if s.index.pending.is_some() {
                        "正在扫描应用…"
                    } else {
                        "自动扫描开始菜单、桌面和已安装的应用。也可拖入快捷方式或目录。"
                    },
                );
                self.button(Box2(238, 184, 112, 35), "添加应用", Op::Add(false));
                self.button(Box2(357, 184, 112, 35), "添加目录", Op::Add(true));
                self.primary(Box2(748, 184, 118, 35), "重新扫描", Op::Reindex);
                self.managed(252);
            }
            Editor::Filters => {
                self.caption(199, "文件搜索快捷键");
                self.card(232, 51);
                self.row(
                    232,
                    "管理主面板内快捷键",
                    "搜索、位置和文件类型",
                    Op::GoKey(KeyLine::Action(hotkey::FILES)),
                );
                self.note(
                    294,
                    &format!(
                        "切换 Everything 文件搜索　{}",
                        s.key_for(hotkey::FILES).label()
                    ),
                );
            }
            Editor::Alias => {
                self.note(148, s.options.alias.as_ref().map_or("", |item| &item.name));
                self.field(Box2(249, 195, 598, 48));
                self.note(253, "多个别名用空格或逗号隔开。留空保存即可移除。");
                self.primary(Box2(735, 307, 111, 37), "保存", Op::Commit);
            }
            Editor::Site => self.site_page(),
            Editor::Type | Editor::Folder => {
                let y = 233;
                self.caption(
                    y - 45,
                    match editor {
                        Editor::Type => "名称                            文件扩展名",
                        _ => "名称                            文件夹",
                    },
                );
                self.field(Box2(248, y - 9, 166, 42));
                self.field(Box2(
                    424,
                    y - 9,
                    if editor == Editor::Folder { 359 } else { 430 },
                    42,
                ));
                if editor == Editor::Folder {
                    self.button(Box2(787, y - 6, 75, 38), "浏览", Op::Add(true));
                }
                self.label(
                    Box2(250, y + 43, 369, 37),
                    match editor {
                        Editor::Type => "多个扩展名用分号隔开。",
                        _ => "盘符会自动列出，无需单独添加。",
                    },
                    13,
                    self.p.soft,
                );
                let editing = s.options.at.is_some();
                self.button(
                    Box2(631, y + 43, 103, 35),
                    if editing {
                        "取消编辑"
                    } else {
                        "清空输入"
                    },
                    Op::ClearForm,
                );
                self.primary(
                    Box2(741, y + 43, 111, 35),
                    if editing { "保存修改" } else { "添加" },
                    Op::Commit,
                );
                self.managed(y + 124);
            }
            Editor::Home => self.home_options(),
            Editor::None => {}
        }
    }
    fn site_page(&mut self) {
        let s = self.state;
        let o = &s.options;
        let editing = o.at.is_some();
        self.field(Box2(248, 142, 166, 42));
        self.field(Box2(424, 142, 438, 42));
        self.field(Box2(248, 194, 269, 42));
        glyph(&self.c, Box2(259, 205, 20, 20), "folder", self.p.accent);
        self.icon_button(
            Box2(476, 196, 39, 38),
            Op::SiteMenu(sites::Menu::Assign),
            "chevron-down",
            18,
        );
        if sites::defaults().any(|site| sites::missing(&s.cfg.sites, &site)) {
            self.button(
                Box2(520, 197, 103, 36),
                "恢复内置",
                Op::SiteMenu(sites::Menu::Restore),
            );
        }
        self.button(
            Box2(630, 197, 103, 36),
            if editing {
                "取消编辑"
            } else {
                "清空输入"
            },
            Op::ClearForm,
        );
        self.primary(
            Box2(741, 197, 121, 36),
            if editing {
                "保存修改"
            } else {
                "添加网页"
            },
            Op::Commit,
        );
        let folders = sites::folders(&s.cfg.sites);
        let rows = s.visible_sites();
        let count = rows.len();
        let all = format!("全部  {}", s.cfg.sites.len());
        let mut tabs = vec![(all.as_str(), Op::SiteFilter(None), o.site_folder.is_none())];
        let overflow = folders.len() > 5;
        for (i, &name) in folders
            .iter()
            .take(if overflow { 4 } else { 5 })
            .enumerate()
        {
            tabs.push((
                sites::label(name),
                Op::SiteFilter(Some(i)),
                o.site_folder.as_deref() == Some(name),
            ));
        }
        if overflow {
            let current = o
                .site_folder
                .as_deref()
                .filter(|f| !folders[..4].contains(f));
            tabs.push((
                current.map(sites::label).unwrap_or("更多"),
                Op::SiteMenu(sites::Menu::Filter),
                current.is_some(),
            ));
        }
        let width = (620 / tabs.len() as i32).min(114);
        for (i, (name, op, selected)) in tabs.into_iter().enumerate() {
            let r = Box2(244 + i as i32 * width, 247, width - 5, 34);
            let hot = self.area(r, op);
            if selected || hot {
                self.c.surface(
                    r,
                    if selected {
                        self.p.selected
                    } else {
                        self.p.hover
                    },
                    8,
                );
            }
            let menu = matches!(op, Op::SiteMenu(_));
            if menu {
                glyph(
                    &self.c,
                    Box2(r.0 + r.2 - 20, r.1 + 10, 14, 14),
                    "chevron-down",
                    self.p.soft,
                );
            }
            self.text(
                Box2(r.0 + 4, r.1, r.2 - if menu { 25 } else { 8 }, r.3),
                name,
                14,
                if selected { self.p.strong } else { self.p.soft },
                selected,
                true,
            );
        }
        let limit = s.per_page();
        let n = count.saturating_sub(o.offset).min(limit);
        if n == 0 {
            self.note(308, "还没有网页，输入名称和网址即可添加。");
            return;
        }
        self.sheet(Box2(240, 291, 626, n as i32 * 46), 13);
        for (j, &i) in rows.iter().enumerate().skip(o.offset).take(limit) {
            let y = 291 + (j - o.offset) as i32 * 46;
            if j > o.offset {
                self.c.surface(Box2(255, y, 596, 1), self.p.line, 0);
            }
            let site = &s.cfg.sites[i];
            let hot = self.area(Box2(245, y + 2, 616, 42), Op::Manage(i));
            if o.at == Some(i) || hot {
                self.c.surface(
                    Box2(245, y + 3, 616, 40),
                    if o.at == Some(i) {
                        self.p.selected
                    } else {
                        self.p.hover
                    },
                    8,
                );
            }
            self.web_icon(&site.name, &site.url, Box2(256, y + 10, 26, 26));
            self.text(
                Box2(293, y, 102, 46),
                &site.name,
                14,
                self.p.ink,
                true,
                false,
            );
            self.label(
                Box2(401, y, 158, 46),
                site.url
                    .split_once("://")
                    .map_or(&*site.url, |(_, tail)| tail)
                    .trim_end_matches('/'),
                13,
                self.p.soft,
            );
            self.center(
                Box2(562, y, 74, 46),
                sites::label(&site.folder),
                13,
                self.p.strong,
            );
            self.button(Box2(643, y + 5, 51, 36), "编辑", Op::Manage(i));
            if j > 0 {
                self.icon_button(Box2(695, y + 5, 36, 36), Op::Up(i), "chevron-up", 16);
            }
            if j + 1 < count {
                self.icon_button(Box2(732, y + 5, 36, 36), Op::Down(i), "chevron-down", 16);
            }
            let r = Box2(773, y + 5, 84, 36);
            let confirm = o.confirm == Some(i);
            if self.area(r, Op::Remove(i)) || confirm {
                self.c
                    .surface(r, if self.p.dark { 0x503844 } else { 0xffeddf }, 7);
            }
            self.center(
                r,
                if confirm { "确认删除" } else { "删除" },
                14,
                self.p.danger(0xb64436),
            );
        }
        self.label(
            Box2(247, 670, 338, 35),
            "在主面板输入文件夹名，可查看整组网页。",
            13,
            self.p.soft,
        );
        self.pager(672, count, o.offset, limit);
    }
    fn managed(&mut self, y: i32) {
        let s = self.state;
        let o = &s.options;
        let n = s.managed_items();
        self.caption(y - 33, &format!("已添加   ·   {n}"));
        if n == 0 {
            self.c.surface(Box2(240, y, 625, 85), self.p.even, 10);
            self.center(Box2(240, y, 625, 85), "还没有自定义项目", 15, self.p.soft);
            return;
        }
        let limit = s.per_page();
        let last = (o.offset + limit).min(n);
        self.card(y, (last - o.offset.min(last)) as i32 * 51);
        for i in o.offset..last {
            let y = y + (i - o.offset) as i32 * 51;
            if o.at == Some(i) {
                self.c
                    .surface(Box2(244, y + 4, 617, 43), self.p.selected, 8);
            }
            if o.editor == Editor::Apps {
                self.label(Box2(256, y, 431, 51), &s.cfg.extra[i], 14, self.p.ink);
            } else {
                let rule = if o.editor == Editor::Type {
                    &s.cfg.filters.types[i]
                } else {
                    &s.cfg.filters.folders[i]
                };
                let (name, value) = (&rule.name, &rule.value);
                self.label(Box2(255, y, 119, 51), name, 14, self.p.ink);
                self.label(Box2(384, y, 255, 51), value, 13, self.p.soft);
                self.button(Box2(644, y + 7, 55, 36), "编辑", Op::Manage(i));
            }
            if i > 0 {
                self.button(Box2(698, y + 8, 36, 35), "↑", Op::Up(i));
            }
            if i + 1 < n {
                self.button(Box2(736, y + 8, 36, 35), "↓", Op::Down(i));
            }
            let r = Box2(778, y + 7, 80, 36);
            let confirm = o.confirm == Some(i);
            if self.area(r, Op::Remove(i)) || confirm {
                self.c
                    .surface(r, if self.p.dark { 0x503844 } else { 0xffeddf }, 6);
            }
            self.center(
                r,
                if confirm { "确认移除" } else { "移除" },
                14,
                self.p.danger(0xb64436),
            );
        }
        self.pager(673, n, o.offset, limit);
    }
}
