use super::*;
impl State {
    pub(super) fn items(&self, ui: &mut Ui, c: &Canvas) {
        let st = style();
        let mut order = self.draft.order.clone();
        let selected = order.len();
        let drag = self.drag.filter(|d| d.moving);
        let target = drag.and_then(|d| d.target);
        if let Some(d) = drag {
            if let Some(to) = target {
                reorder(&mut order, d.from, to);
            }
        }
        let hint = match ui.sub {
            Sub::Input(Field::Tag(i)) => format!("{} · 回车确认，Esc 取消", ITEMS[i]),
            _ if drag.is_some() && target.is_none() => "松开取消排序".into(),
            _ if drag.is_some() => "松开移到此处".into(),
            _ => format!("已选 {selected} 项 · 拖动排序，点击改标签"),
        };
        label(
            c,
            Box2(20, 113, 354, 29),
            &hint,
            12,
            theme().soft,
            DT_LEFT,
            false,
        );
        order.extend((0..ITEMS.len()).filter(|id| !self.draft.order.contains(id)));
        let mut preview = None;
        for (slot, &i) in order.iter().enumerate() {
            let a = item_area(slot);
            let chosen = slot < selected;
            let editing = ui.sub == Sub::Input(Field::Tag(i));
            let hot = if chosen {
                ui.target(
                    Box2(a.0, a.1, 153, 38),
                    Op::SpaceMonitor(Change::Edit(Field::Tag(i))),
                )
            } else {
                ui.target(a, Op::SpaceMonitor(Change::Item(i)))
            } && drag.is_none();
            let moving = target == Some(slot);
            let fill = if moving || hot {
                theme().selected
            } else if chosen {
                theme().hover
            } else {
                theme().raised()
            };
            if theme().tactile() {
                c.press_key(a, chosen && !moving, hot || moving, 9);
            } else {
                c.surface(a, fill, 10);
            }
            if moving {
                unsafe { ring(c, a, 10, theme().strong) }
            }
            let badge = Box2(a.0 + 6, a.1 + 8, 22, 22);
            if theme().tactile() {
                use space_theme::Finish;
                c.finish(badge, if chosen { Finish::Teal } else { Finish::Inset }, 11);
            } else {
                c.surface(
                    badge,
                    if chosen { theme().strong } else { theme().even },
                    11,
                );
            }
            let index = if chosen {
                (slot + 1).to_string()
            } else {
                "+".into()
            };
            label(
                c,
                badge,
                &index,
                12,
                if chosen {
                    theme().on_accent()
                } else {
                    theme().soft
                },
                DT_CENTER,
                false,
            );
            if !chosen {
                preferences::ink(
                    c,
                    Box2(a.0 + 35, a.1, 137, 38),
                    ITEMS[i],
                    15,
                    theme().ink,
                    DT_LEFT,
                    st.bold,
                    &st.font,
                );
                continue;
            }
            if hot || moving || editing {
                preview = Some(i);
            }
            if editing {
                let r = Box2(a.0 + 32, a.1 + 4, 120, 30);
                c.surface(r, theme().raised(), 6);
                unsafe { ring(c, r, 6, theme().strong) }
            } else {
                preferences::ink(
                    c,
                    Box2(a.0 + 33, a.1, 72, 38),
                    ITEMS[i],
                    14,
                    theme().ink,
                    DT_LEFT,
                    true,
                    &st.font,
                );
                let tag = Box2(a.0 + 110, a.1 + 6, 42, 26);
                c.surface(tag, theme().raised(), 6);
                let text = &self.draft.labels[i];
                preferences::ink(
                    c,
                    Box2(tag.0 + 2, tag.1, 38, 26),
                    if text.is_empty() { "—" } else { text },
                    14,
                    theme().strong,
                    DT_CENTER,
                    true,
                    &st.font,
                );
            }
            let remove = Box2(a.0 + 153, a.1, 24, 38);
            let over = ui.target(remove, Op::SpaceMonitor(Change::Remove(i)));
            if over && drag.is_none() {
                c.surface(Box2(remove.0 + 1, a.1 + 8, 22, 22), theme().raised(), 9);
            }
            label(
                c,
                remove,
                "×",
                16,
                if over {
                    theme().danger(0x985043)
                } else {
                    theme().soft
                },
                DT_CENTER,
                false,
            );
        }
        if ui.notice.is_empty() {
            if let (Some(i), Some(s)) = (preview, &self.saved) {
                let text = format!("{}  {}", self.draft.labels[i], s.values[i]);
                label(
                    c,
                    Box2(133, 515, 119, 39),
                    &text,
                    13,
                    theme().strong,
                    DT_CENTER,
                    true,
                );
            }
        }
    }
    pub(super) fn layout(&self, ui: &mut Ui, c: &Canvas) {
        let v = self.draft.clone();
        card(c, 117, 220);
        ui.row(
            c,
            117,
            "任务栏字体",
            if v.font.is_empty() {
                "系统默认"
            } else {
                &v.font
            },
            Op::Font,
        );
        for (i, (s, n)) in [("字号", v.size), ("行距", v.spacing), ("边距", v.gap)]
            .into_iter()
            .enumerate()
        {
            let y = 161 + 44 * i as i32;
            rule(c, y);
            ui.step(c, y, s, n, i, None)
        }
        rule(c, 293);
        ui.toggle(c, 293, "文字加粗", v.bold, Op::Bold);
        caption(c, 341, "文字颜色");
        if v.ink == 3 {
            let a = Box2(217, 340, 162, 31);
            ui.target(a, Op::SpaceMonitor(Change::Edit(Field::Color)));
            c.surface(Box2(239, 345, 20, 20), v.color, 6);
            label(
                c,
                Box2(264, 340, 103, 31),
                &format!("#{:06X}  ›", v.color),
                12,
                theme().strong,
                DT_RIGHT,
                false,
            );
        }
        ui.segment(c, 372, ["自动", "白色", "深色", "自定义"], v.ink, 1);
        caption(c, 416, "任务栏位置与空间不足时的处理");
        ui.segment(
            c,
            446,
            ["自动让位", "隐藏", "固定顶部", "轮流显示"],
            if v.place == 0 && !v.auto_space {
                3
            } else {
                v.place
            },
            0,
        );
    }
    pub(super) fn appearance(&self, ui: &mut Ui, c: &Canvas) {
        let prefs = self.draft.appearance;
        card(c, 117, 352);
        ui.toggle(
            c,
            117,
            "按场景切换任务栏外观",
            prefs.enabled,
            Op::SpaceMonitor(Change::Appearance),
        );
        for (i, &title) in SCENES.iter().enumerate() {
            let y = 161 + 44 * i as i32;
            rule(c, y);
            let label = BRUSHES
                .get(prefs.modes[i] as usize)
                .copied()
                .unwrap_or("系统原样");
            ui.row(c, y, title, label, Op::SpaceMonitor(Change::Scene(i)));
        }
        let Some(saved) = &self.saved else { return };
        let hint = if prefs != saved.settings.appearance {
            "保存后应用新的任务栏外观".to_string()
        } else {
            match saved.appearance {
                AppearanceStatus::Active(i) if i < SCENES.len() => {
                    format!("当前场景 · {}", SCENES[i])
                }
                AppearanceStatus::Incompatible => "外观组件等待重载，下次登录后生效".into(),
                AppearanceStatus::Conflict => "请先退出 TranslucentTB 或独立试作".into(),
                AppearanceStatus::Unsupported => "目前支持单屏右侧竖向任务栏".into(),
                AppearanceStatus::Failed => "外观暂时不可用，稍后自动重试".into(),
                AppearanceStatus::Off if !prefs.enabled => "已关闭 · 保留各场景设置".into(),
                _ => "正在连接任务栏…".into(),
            }
        };
        caption(c, 471, &hint);
    }
    pub(super) fn choose_brush(&self, ui: &mut Ui, c: &Canvas, index: usize) {
        caption(c, 67, "选择该场景下的任务栏外观");
        let first = usize::from(index != 6);
        card(c, 103, (BRUSHES.len() - first) as i32 * 52);
        for (mode, &name) in BRUSHES.iter().enumerate().skip(first) {
            let y = 103 + (mode - first) as i32 * 52;
            if mode != first {
                rule(c, y);
            }
            let r = Box2(22, y + 3, 352, 46);
            let selected = self.draft.appearance.modes[index] as usize == mode;
            let hot = ui.target(r, Op::SpaceMonitor(Change::Brush(index, mode as u8)));
            if hot || selected {
                c.surface(
                    r,
                    if selected {
                        theme().selected
                    } else {
                        theme().even
                    },
                    9,
                );
            }
            label(
                c,
                Box2(34, y, 203, 52),
                name,
                15,
                if selected {
                    theme().strong
                } else {
                    theme().ink
                },
                DT_LEFT,
                selected,
            );
            let info = match mode {
                0 => "不单独覆盖",
                1 | 2 => "隐藏分隔线",
                _ => "保留分隔线",
            };
            label(
                c,
                Box2(235, y, 124, 52),
                if selected { "已选择" } else { info },
                13,
                theme().soft,
                DT_RIGHT,
                false,
            );
        }
        ui.button(c, Box2(18, 508, 112, 40), "返回", Op::Back, false);
    }
    pub(super) fn network(&self, ui: &mut Ui, c: &Canvas) {
        let v = &self.draft;
        let snap = self.saved.as_ref().unwrap();
        let active = snap.link.as_ref();
        let chosen = if let Some((_, name)) = v.adapter.split_once(" | ") {
            name.to_owned()
        } else if snap.settings.adapter.is_empty() {
            format!("自动选择 · {}", active.map_or("等待连接", |a| &a.alias))
        } else {
            "自动选择".to_owned()
        };
        card(c, 118, 156);
        ui.row(
            c,
            118,
            "统计网卡",
            &chosen,
            Op::SpaceMonitor(Change::Adapter),
        );
        let detail = if v.adapter != snap.settings.adapter {
            "保存后切换网卡并重新采样"
        } else {
            active.map_or("暂无可用网卡", |a| &a.description)
        };
        label(
            c,
            Box2(33, 157, 329, 22),
            detail,
            12,
            theme().soft,
            DT_LEFT,
            false,
        );
        rule(c, 184);
        ui.toggle(
            c,
            185,
            "使用比特 / 秒",
            v.bits,
            Op::SpaceMonitor(Change::Bits),
        );
        rule(c, 229);
        ui.row(
            c,
            230,
            "应用流量",
            if v.app_network {
                "记录与刷新间隔"
            } else {
                "记录已停用"
            },
            Op::SpaceMonitor(Change::Tab(4)),
        );
        caption(c, 279, "网速单位");
        ui.segment(c, 306, ["自动", "固定 K", "固定 M", "原始值"], v.units, 2);
        caption(c, 350, "采样间隔");
        ui.segment(c, 377, ["0.5 秒", "1 秒", "2 秒", "5 秒"], v.interval, 3);
        ui.button(
            c,
            Box2(18, 430, 116, 42),
            "应用网络",
            Op::Command(APP_NETWORK),
            true,
        );
        ui.button(
            c,
            Box2(140, 430, 116, 42),
            "查看迹录",
            Op::Command(MONITOR),
            false,
        );
        ui.button(
            c,
            Box2(262, 430, 116, 42),
            "导出流量 CSV",
            Op::SpaceMonitor(Change::ExportCsv),
            false,
        );
        label(
            c,
            Box2(21, 475, 354, 23),
            "本地按小时汇总应用收发量，含本机通信。",
            12,
            theme().soft,
            DT_LEFT,
            false,
        );
    }
    pub(super) fn apps(&self, ui: &mut Ui, c: &Canvas) {
        let sample = ["0.5 秒", "1 秒", "2 秒", "5 秒"]
            [self.saved.as_ref().unwrap().settings.interval.min(3)];
        card(c, 118, 97);
        ui.toggle(
            c,
            119,
            "按应用记录流量",
            self.draft.app_network,
            Op::SpaceMonitor(Change::AppNetwork),
        );
        label(
            c,
            Box2(33, 161, 330, 40),
            "按小时汇总各应用收发量，包含本机通信。",
            12,
            theme().soft,
            DT_LEFT,
            false,
        );
        card(c, 227, 178);
        label(
            c,
            Box2(33, 234, 137, 34),
            "弹窗刷新间隔",
            14,
            theme().ink,
            DT_LEFT,
            true,
        );
        label(
            c,
            Box2(174, 234, 186, 34),
            &format!("当前采样  {sample}"),
            13,
            theme().soft,
            DT_RIGHT,
            false,
        );
        for (i, title) in ["跟随采样", "1 秒", "2 秒", "3 秒", "5 秒", "10 秒"]
            .iter()
            .enumerate()
        {
            let a = Box2(
                31 + 113 * (i % 3) as i32,
                272 + 43 * (i / 3) as i32,
                106,
                36,
            );
            ui.button(
                c,
                a,
                title,
                Op::SpaceMonitor(Change::Refresh(i)),
                self.refresh == Some(network::INTERVALS[i]),
            );
        }
        let note = if self.refresh.is_none() {
            "无法读取刷新设置，已保护原文件"
        } else {
            "间隔即时生效，仅影响流量弹窗。"
        };
        label(
            c,
            Box2(33, 357, 330, 34),
            note,
            12,
            theme().soft,
            DT_LEFT,
            false,
        );
        ui.button(
            c,
            Box2(18, 429, 168, 43),
            "流量历史",
            Op::Command(APP_HISTORY),
            false,
        );
        ui.button(
            c,
            Box2(197, 429, 181, 43),
            "导出流量 CSV",
            Op::SpaceMonitor(Change::ExportCsv),
            false,
        );
    }
    pub(super) fn hardware(&self, ui: &mut Ui, c: &Canvas) {
        let v = &self.draft;
        caption(c, 115, "在迹录中保留硬件历史");
        let shown = v.taskbar_sensors();
        let displayed = [shown.cpu, shown.gpu || shown.load, shown.disk];
        for (i, name) in ["CPU 温度", "显卡占用和温度", "硬盘温度"]
            .iter()
            .enumerate()
        {
            let y = 147 + 91 * i as i32;
            card(c, y, 82);
            ui.toggle(
                c,
                y + 2,
                name,
                v.sensor_history[i],
                Op::SpaceMonitor(Change::History(i)),
            );
            let mut uses = Vec::new();
            if v.sensor_history[i] {
                uses.push("迹录历史");
            }
            if displayed[i] {
                uses.push("任务栏");
            }
            if v.enabled[i + 2] {
                uses.push("温度提醒");
            }
            let text = if uses.is_empty() {
                "仅展开机况概览时读取".into()
            } else {
                format!("用于{}", uses.join("、"))
            };
            label(
                c,
                Box2(33, y + 43, 330, 28),
                &text,
                12,
                theme().soft,
                DT_LEFT,
                false,
            );
        }
        for (line, text) in [
            "关闭历史后保留已有记录，停止追加该项数据。",
            "任务栏、提醒和展开的机况概览仍可按需读取。",
        ]
        .into_iter()
        .enumerate()
        {
            label(
                c,
                Box2(25, 426 + line as i32 * 25, 350, 25),
                text,
                12,
                theme().soft,
                DT_LEFT,
                false,
            );
        }
    }

    pub(super) fn alerts(&self, ui: &mut Ui, c: &Canvas) {
        let v = self.draft.clone();
        card(c, 118, 312);
        for (i, s) in ALERTS.iter().enumerate() {
            let y = 118 + i as i32 * 44;
            if i != 0 {
                rule(c, y)
            }
            if ui.target(Box2(23, y, 178, 44), Op::SpaceMonitor(Change::Toggle(i))) {
                c.surface(Box2(23, y + 2, 178, 40), theme().even, 9)
            }
            switch(c, 32, y + 12, v.enabled[i]);
            label(c, Box2(79, y, 123, 44), s, 14, theme().ink, DT_LEFT, false);
            ui.button(
                c,
                Box2(215, y + 5, 85, 34),
                &number(Some(v.threshold[i].into())),
                Op::SpaceMonitor(Change::Edit(Field::Threshold(i))),
                false,
            );
            if i == 0 {
                ui.button(
                    c,
                    Box2(306, y + 5, 58, 34),
                    v.unit(i),
                    Op::SpaceMonitor(Change::Unit),
                    false,
                )
            } else {
                label(
                    c,
                    Box2(306, y, 58, 44),
                    v.unit(i),
                    13,
                    theme().soft,
                    DT_CENTER,
                    false,
                )
            }
        }
        rule(c, 382);
        ui.row(
            c,
            382,
            "冷却间隔",
            &format!("{} 秒", number(Some(v.cooldown.into()))),
            Op::SpaceMonitor(Change::Edit(Field::Cooldown)),
        );
        ui.button(
            c,
            Box2(18, 444, 133, 40),
            "测试通知",
            Op::SpaceMonitor(Change::Test),
            false,
        );
        label(
            c,
            Box2(156, 444, 217, 40),
            "流量达到阈值每天提醒一次",
            12,
            theme().soft,
            DT_RIGHT,
            false,
        );
    }
}
