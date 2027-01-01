use super::*;

impl Painter<'_> {
    pub(super) fn keycaps(&mut self, right: i32, mid: i32, label: &str, hot: bool) {
        let p = self.p;
        let fill = if hot { p.card } else { p.field };
        let border = if hot {
            p.accent
        } else {
            art::blend(p.rim, p.soft, 0.12)
        };
        for (part, area) in
            crate::view::panel::keycap_layout(label, right, mid, self.style.secondary)
        {
            let Box2(x, y, w, h) = area;
            if p.tactile() {
                self.c.press_key(area, false, hot, 5);
            } else {
                self.c.surface(Box2(x, y + 1, w, h), border, 5);
                self.c.plate(area, fill, border, 5);
            }
            self.text(
                area,
                part,
                15,
                if hot { p.strong } else { p.ink },
                true,
                true,
            );
        }
    }
    pub(super) fn function_keys(&mut self) {
        let s = self.state;
        let o = &s.options;
        let p = self.p;
        let group = o.key_group;
        self.button(Box2(611, 90, 119, 34), "恢复本类", Op::ResetGroup);
        self.button(Box2(739, 90, 127, 34), "恢复全部", Op::ResetFunctions);
        let rail = Box2(240, 131, 626, 44);
        if p.tactile() {
            self.c.finish(rail, Finish::Inset, 12);
        } else {
            self.c
                .surface(rail, art::blend(p.line, p.settings, 0.38), 12);
        }
        for (i, g) in KeyGroup::ALL.into_iter().enumerate() {
            let r = Box2(244 + 207 * i as i32, 135, 204, 36);
            let active = group == g;
            let hot = self.area(r, Op::KeyScope(g));
            if p.tactile() {
                self.c.press_key(r, active, hot, 9);
            } else if active {
                self.elevate(r, 9);
                self.c.plate(r, p.card, p.line, 9);
            } else if hot {
                self.c.surface(r, p.bar, 9);
            }
            self.text(
                r,
                g.label(),
                15,
                if active { p.strong } else { p.ink },
                active,
                true,
            );
        }
        let rows = s.key_lines();
        let n = rows.len();
        // Keep the first row and the clicked binding anchored. A draft takes
        // one extra row, borrowing that space at the bottom of the list.
        let start = o.key_offset.min(n.saturating_sub(shortcuts::KEY_ROWS));
        let visible = shortcuts::KEY_ROWS - usize::from(o.prefix.is_some());
        for (i, (filter, label)) in [
            (KeyFilter::All, "全部"),
            (KeyFilter::Modified, "已修改"),
            (KeyFilter::Empty, "未设置"),
            (KeyFilter::Conflict, "冲突"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Box2(240 + i as i32 * 84, 185, 78, 32);
            let selected = o.key_filter == filter;
            let hover = self.area(r, Op::FilterKeys(filter));
            self.segment(r, selected, hover, 8);
            self.text(
                r,
                label,
                14,
                if selected { p.strong } else { p.soft },
                selected,
                true,
            );
        }
        if n > visible {
            self.right(
                Box2(622, 185, 156, 32),
                &format!(
                    "{}–{}  /  {}",
                    grouped(start + 1),
                    grouped(start + visible),
                    grouped(n)
                ),
                13,
                p.soft,
            );
            if start > 0 {
                self.button(Box2(788, 185, 34, 32), "↑", Op::Prev);
            }
            if start + visible < n {
                self.button(Box2(831, 185, 34, 32), "↓", Op::Next);
            }
        }
        if let (Some(draft), Some(plan)) = (o.prefix, s.prefix_plan()) {
            self.prefix_help(draft, plan);
        } else if let Some(prompt) = &o.exchange {
            self.label(Box2(241, 219, 434, 36), &prompt.text, 14, p.strong);
            self.primary(Box2(681, 222, 103, 31), prompt.confirm, Op::ConfirmExchange);
            self.button(Box2(790, 222, 74, 31), "取消", Op::CancelFunction);
        } else if !s.issue().is_empty() {
            self.label(Box2(241, 219, 625, 36), s.issue(), 14, p.danger(0xb54d32));
        } else {
            let help = match s.hover {
                Some(Op::ResetFunction(id)) => format!(
                    "恢复「{}」的默认键位    {}",
                    shortcuts::name(id),
                    shortcuts::default_key(id).label()
                ),
                _ if o.recording == Some(65) => "切换应用时保留当前窗口，剪藏也使用此键。".into(),
                _ if o.recording == Some(0) => {
                    "请按下新的唤出键，按 Esc 取消。主面板需要保留一个唤出键。".into()
                }
                _ if o.recording.is_some() => {
                    "请按下组合键。按 Esc 取消，按 Delete 解除绑定。".into()
                }
                Some(Op::Function(65)) => {
                    "切换应用时保留窗口，允许其他窗口覆盖。再按一次恢复自动收起。".into()
                }
                _ => match group {
                    KeyGroup::Panel => "点击一行修改快捷键。数字直选可点选按键，数字对应项目位置。",
                    KeyGroup::Windows => "窗口通用键由本体管理，各模块内部操作从下方进入。",
                    _ => "点击一行后按组合键，例如 Ctrl + 空格 或 Alt + 空格 + K。",
                }
                .into(),
            };
            self.label(Box2(241, 219, 625, 36), &help, 14, p.soft);
        }
        if rows.is_empty() {
            self.sheet(Box2(240, 281, 626, 118), 14);
            self.center(
                Box2(241, 300, 624, 78),
                match o.key_filter {
                    KeyFilter::Conflict => "当前分类没有冲突的快捷键",
                    KeyFilter::Modified => "当前分类没有修改过的快捷键",
                    _ => "当前分类没有未设置的快捷键",
                },
                15,
                p.soft,
            );
        }
        let page = &rows[start..(start + shortcuts::KEY_ROWS).min(n)];
        let list = &page[..visible.min(page.len())];
        let sections = page
            .iter()
            .enumerate()
            .filter(|(i, row)| *i == 0 || page[*i - 1].title() != row.title())
            .count();
        let height = if list.is_empty() {
            46
        } else {
            let slots = page.len().max(list.len() + usize::from(o.prefix.is_some()));
            ((400 - 28 * sections as i32) / slots as i32).clamp(40, 53)
        };
        let mut y = 254;
        for chunk in list.chunk_by(|a, b| a.title() == b.title()) {
            self.caption(y, chunk[0].title());
            y += 28;
            let more = o
                .prefix
                .is_some_and(|d| chunk.contains(&KeyLine::Action(d.id)));
            self.sheet(
                Box2(240, y, 626, height * (chunk.len() as i32 + i32::from(more))),
                12,
            );
            for (i, &row) in chunk.iter().enumerate() {
                if i != 0 {
                    self.c.surface(Box2(259, y, 588, 1), p.line, 0);
                }
                match row {
                    KeyLine::Action(id) => {
                        if let Some(draft) = o.prefix.filter(|d| d.id == id) {
                            self.prefix_row(draft, y, height);
                            y += height;
                        } else {
                            self.key_row(id, y, height);
                        }
                    }
                    KeyLine::Delay => {
                        let mid = y + height / 2;
                        if o.highlight == Some(row) {
                            self.c
                                .surface(Box2(244, y + 3, 618, height - 6), p.selected, 9);
                        }
                        glyph(&self.c, Box2(260, mid - 10, 20, 20), "clock", p.accent);
                        self.label(Box2(294, y, 156, height), "编号显示延迟", 15, p.ink);
                        self.label(Box2(466, y, 145, height), "快按无需等待", 13, p.soft);
                        self.field(Box2(631, mid - 16, 178, 32));
                        self.button(Box2(632, mid - 15, 36, 30), "−", Op::NumberDelay(-20));
                        self.center(
                            Box2(668, mid - 16, 103, 32),
                            &format!("{} 毫秒", grouped(s.cfg.number_delay)),
                            14,
                            p.ink,
                        );
                        self.button(Box2(771, mid - 15, 36, 30), "＋", Op::NumberDelay(20));
                        if s.cfg.number_delay != 180 {
                            self.icon_button(
                                Box2(821, mid - 17, 36, 34),
                                Op::NumberDelay(0),
                                "refresh",
                                17,
                            );
                        }
                    }
                }
                y += height;
            }
        }
        if group == KeyGroup::Windows && o.key_filter == KeyFilter::All {
            self.caption(y + 19, "模块内部");
            self.card(y + 52, 102);
            self.row(
                y + 52,
                "剪藏快捷键",
                "历史、独立存储、表情、符号和颜文字",
                Op::Command(catalog::CLIP_KEYS),
            );
            self.row(
                y + 103,
                "便笺操作表",
                "查看便笺与窗序操作",
                Op::Command(frame::TOOLS_HELP),
            );
        }
        self.button(
            Box2(240, 673, 112, 34),
            "快捷键速查",
            Op::Command(frame::HELP_ACTION),
        );
        if let (Some(d), Some(plan)) = (o.prefix, s.prefix_plan()) {
            let helper = if !plan.available() {
                "Esc 取消     Delete 关闭"
            } else if matches!(plan, shortcuts::PrefixPlan::Swap(_)) {
                "Enter 确认更改     Esc 取消"
            } else if !d.enabled {
                "Enter 完成     Esc 取消"
            } else {
                "Enter 完成     Esc 取消     Delete 关闭"
            };
            self.center(Box2(352, 673, 352, 34), helper, 13, p.soft);
        } else if n > visible {
            self.center(
                Box2(365, 673, 325, 34),
                "滚轮或 Page Up / Down 浏览更多",
                13,
                p.soft,
            );
        }
        self.button(
            Box2(704, 673, 162, 34),
            "重载快捷键和设置",
            Op::Command(view::RELOAD),
        );
    }
    fn prefix_help(&mut self, d: shortcuts::PrefixDraft, plan: shortcuts::PrefixPlan) {
        use shortcuts::PrefixPlan::*;
        let s = self.state;
        let p = self.p;
        let (msg, color) = if !s.notice.is_empty() || s.revision.blocked() {
            (s.issue().to_owned(), p.danger(0xb54d32))
        } else {
            match plan {
                Empty => (
                    "选一个或多个按键。若要关闭数字直选，点按名称旁的开关。".into(),
                    p.warning(0x946018),
                ),
                Invalid => (
                    "不使用空格时，只支持 Ctrl 或 Ctrl + Shift 搭配数字。".into(),
                    p.warning(0x946018),
                ),
                Clip(label) => (
                    format!("与剪藏「{label}」冲突，请换一个组合。"),
                    p.danger(0xb54d32),
                ),
                Taken(other) => (
                    format!("与「{}」冲突，请换一个组合。", shortcuts::name(other)),
                    p.danger(0xb54d32),
                ),
                Swap(other) => {
                    let name = shortcuts::name(other);
                    let text = if s.key_for(d.id) == prefs::NONE {
                        format!("改用这组按键后，「{name}」的数字直选将关闭。")
                    } else {
                        format!(
                            "「{name}」正在使用这组按键，交换后将改为 {}。",
                            s.key_for(d.id).label()
                        )
                    };
                    (text, p.warning(0x946018))
                }
                Ready if !d.enabled => (
                    format!(
                        "关闭后，仍可用方向键或鼠标选择「{}」。",
                        shortcuts::name(d.id)
                    ),
                    p.soft,
                ),
                Ready => (
                    "点选按键或直接按下组合键。1 至 9 对应前九项，0 对应第十项。".into(),
                    p.soft,
                ),
            }
        };
        self.label(Box2(241, 219, 625, 36), &msg, 14, color);
    }

    fn prefix_row(&mut self, d: shortcuts::PrefixDraft, y: i32, h: i32) {
        use shortcuts::PrefixPlan;
        let s = self.state;
        let p = self.p;
        let plan = s.prefix_plan().unwrap();
        let panel = Box2(245, y + 4, 616, 2 * h - 8);
        let tint = art::blend(p.card, p.selected, if p.dark { 0.58 } else { 0.42 });
        self.c
            .plate(panel, tint, art::blend(p.rim, p.accent, 0.24), 10);
        let top = y + h / 2 + 1;
        let mid = y + h + h / 2 - 3;
        let icon = match d.id {
            hotkey::RECENT => "clock",
            hotkey::FIXED => "pin",
            _ => "search",
        };
        glyph(&self.c, Box2(260, top - 10, 20, 20), icon, p.accent);
        self.text(
            Box2(294, top - 17, 80, 34),
            shortcuts::name(d.id),
            15,
            p.strong,
            true,
            false,
        );
        self.toggle(Box2(374, top - 16, 50, 32), d.enabled, Op::TogglePrefix);
        let preview = match plan {
            _ if !d.enabled => "已关闭".to_owned(),
            PrefixPlan::Empty => "请选择按键".to_owned(),
            PrefixPlan::Invalid => "请补上空格或调整组合".to_owned(),
            PrefixPlan::Taken(_) | PrefixPlan::Clip(_) => "这组按键已被占用".to_owned(),
            _ => format!(
                "示例　{}   →   第 5 项",
                prefs::key(d.mods, '5' as u32).label()
            ),
        };
        self.right(Box2(435, top - 16, 408, 32), &preview, 14, p.soft);
        for (x, w, part, label) in [
            (294, 64, 2, "Ctrl"),
            (365, 56, 1, "Alt"),
            (428, 64, 4, "Shift"),
            (499, 69, prefs::SPACE, "空格"),
        ] {
            let r = Box2(x, mid - 16, w, 32);
            let selected = d.enabled && d.mods & part != 0;
            let hover = d.enabled && self.area(r, Op::PrefixPart(part));
            let ink = if !d.enabled {
                art::blend(p.soft, tint, 0.38)
            } else if selected || hover {
                p.strong
            } else {
                p.ink
            };
            let (fill, rim) = if !d.enabled {
                (tint, p.line)
            } else if selected {
                (
                    if hover {
                        art::blend(p.selected, p.accent, 0.15)
                    } else {
                        p.selected
                    },
                    p.accent,
                )
            } else {
                (p.card, if hover { p.strong } else { p.rim })
            };
            if p.tactile() && d.enabled {
                self.c.press_key(r, selected, hover, 7);
            } else {
                self.c.plate(r, fill, rim, 7);
            }
            self.text(r, label, 14, ink, selected, true);
        }
        self.center(Box2(570, mid - 16, 80, 32), "＋ 数字", 14, p.soft);
        self.button(Box2(669, mid - 16, 66, 32), "取消", Op::CancelFunction);
        let apply = Box2(741, mid - 16, 102, 32);
        if plan.available() {
            let label = if matches!(plan, PrefixPlan::Swap(_)) {
                if s.key_for(d.id) == prefs::NONE {
                    "改用此键"
                } else {
                    "交换键位"
                }
            } else {
                "完成"
            };
            self.primary(apply, label, Op::ApplyPrefix);
        } else {
            self.c.surface(apply, p.line, 7);
            self.center(apply, "完成", 14, p.soft);
        }
    }

    fn key_row(&mut self, id: u8, y: i32, h: i32) {
        let s = self.state;
        let o = &s.options;
        let p = self.p;
        let key = s.key_for(id);
        let active = o.recording == Some(id);
        let modified = key != shortcuts::default_key(id);
        let mid = y + h / 2;
        let r = Box2(244, y + 3, 618, h - 6);
        let hot = self.area(
            Box2(r.0, r.1, if modified { 570 } else { 618 }, r.3),
            Op::Function(id),
        );
        let pointed = o.highlight == Some(KeyLine::Action(id));
        if active || hot || pointed {
            self.c.surface(
                r,
                if active || pointed {
                    p.selected
                } else {
                    p.hover
                },
                10,
            );
        }
        let icon = match id {
            0 => "s",
            54 => "options",
            3 => "keys",
            47 => "type",
            43 => "control",
            40 => "note",
            50 => "drawer",
            51 => "mix",
            42 => "bars",
            41 => "layout",
            52 => "monitor",
            53 => "network",
            55 => "palette",
            hotkey::RECENT | hotkey::HISTORY => "clock",
            hotkey::FIXED => "pin",
            hotkey::RESULTS | hotkey::FILES => "search",
            hotkey::OVERVIEW => "today",
            hotkey::OPTIONS => "options",
            hotkey::OPEN | hotkey::NEXT => "next",
            hotkey::PREV => "back",
            hotkey::LOCATE => "folder",
            hotkey::COPY_PATH => "note",
            61 => "world",
            62 => "folder",
            63 => "tag",
            _ => "refresh",
        };
        if id == crate::shortcuts::PIN {
            pin(&self.c, self.p, 270, mid, 1., true, false);
        } else {
            glyph(&self.c, Box2(260, mid - 10, 20, 20), icon, p.accent);
        }
        let name = shortcuts::name(id);
        let hint = if s.bindings.unavailable.contains(&id) {
            "已占用"
        } else if key.mods & prefs::SPACE != 0
            && disabled()
            && !(hotkey::is_prefix(id) && key.mods == prefs::SPACE)
        {
            "键控已暂停"
        } else if id == 65 {
            "仅当前窗口"
        } else {
            ""
        };
        let show_hint = !hint.is_empty() && !active && key.label().matches(" + ").count() < 3;
        let name_width = if show_hint { 166 } else { 224 };
        self.label(Box2(294, mid - 17, name_width, 34), name, 15, p.ink);
        if show_hint {
            self.label(
                Box2(472, mid - 16, 112, 32),
                hint,
                13,
                if hint == "已占用" {
                    p.danger(0xb54d32)
                } else {
                    p.soft
                },
            );
        }
        if active {
            let mods = modifiers() & 7;
            if o.exchange.is_none() && (o.held_space.is_some() || mods != 0) {
                let mut label = prefs::key(o.held_space.unwrap_or(mods), 32).label();
                if o.held_space.is_none() {
                    label.truncate(label.len() - "空格".len());
                } else {
                    label.push_str(" + ");
                }
                label.push('…');
                self.keycaps(809, mid, &label, true);
            } else {
                let r = Box2(645, mid - 16, 164, 32);
                if p.tactile() {
                    self.c.finish(r, Finish::Teal, 8);
                } else {
                    self.c.surface(r, p.strong, 8);
                }
                self.center(
                    r,
                    if o.exchange.is_some() {
                        "等待确认"
                    } else {
                        "请按下组合键"
                    },
                    14,
                    p.on_accent(),
                );
            }
        } else if key == prefs::NONE {
            let r = Box2(711, mid - 15, 98, 30);
            if p.tactile() {
                self.c
                    .finish(r, if hot { Finish::Amber } else { Finish::Inset }, 8);
            } else {
                self.c
                    .plate(r, if hot { p.card } else { p.settings }, p.line, 8);
            }
            self.center(
                r,
                if hotkey::is_prefix(id) {
                    if hot {
                        "点击编辑"
                    } else {
                        "已关闭"
                    }
                } else if hot {
                    "+  添加"
                } else {
                    "+  未设置"
                },
                13,
                if hot { p.strong } else { p.soft },
            );
        } else {
            self.keycaps(809, mid, &key.label(), hot);
            if hot && !modified && hotkey::is_prefix(id) {
                glyph(&self.c, Box2(831, mid - 8, 16, 16), "pen", p.strong);
            }
        }
        if modified {
            self.icon_button(
                Box2(821, mid - 17, 36, 34),
                Op::ResetFunction(id),
                "refresh",
                17,
            );
        }
    }
}
