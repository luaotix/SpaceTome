//! Alternative controls below the existing Data & backups toolbar. As with
//! all settings, drawing with a null DC produces exactly the same commands.
use super::*;
use recovery::{selective, Action, Selection, View, ROWS, SCOPES};

impl Painter<'_> {
    pub(super) fn backup_options(&mut self, scope: BackupScope) {
        let browser = &self.state.recovery;
        let name = SCOPES.iter().find(|x| x.0 == scope).map_or("", |x| x.1);
        if !browser.applying() {
            for (i, (category, label)) in SCOPES.into_iter().enumerate() {
                self.choice(
                    Box2(240 + i as i32 * 159, 139, 149, 37),
                    label,
                    scope == category,
                    Op::Recovery(Action::Category(category)),
                );
            }
        }
        match &browser.view {
            View::Closed | View::Loading => {
                self.caption(193, "备份版本");
                self.note(229, "正在读取备份…");
            }
            View::Applying(_) => {
                self.caption(149, &format!("正在恢复{name}"));
                self.sheet(Box2(240, 186, 626, 121), 13);
                self.excerpt(
                    Box2(259, 206, 588, 83),
                    "正在核对备份和可用空间。检查通过后会先保存当前资料，再恢复所选内容。完成后 SpaceTome 会自动重启并在这里显示结果。",
                );
            }
            View::Failed { message, .. } => self.recovery_message("未能完成操作", message, false),
            View::Finished(report) => match &report.result {
                Ok(folder) => {
                    let message = format!("恢复前的完整资料已保存在程序目录下，核对无误后可自行移走或清理。\n\nRecovery\\{folder}\\Profile");
                    self.recovery_message(&format!("{name}已恢复"), &message, true);
                }
                Err(error) => self.recovery_message("恢复过程遇到问题", error, false),
            },
            View::Ready(s) => {
                if let Some(confirm) = browser.review {
                    self.confirm_backup(scope, name, s, confirm);
                    return;
                }
                self.versions(s);
                if s.page.versions.is_empty() {
                    self.note(232, &format!("还没有可用的{name}备份。"));
                    return;
                }
                match &s.page.preview {
                    Err(error) => {
                        self.caption(287, "此版本无法读取");
                        self.sheet(Box2(240, 325, 626, 199), 13);
                        self.excerpt(Box2(259, 343, 588, 166), error);
                    }
                    Ok(_) if selective(scope) => self.backup_items(scope, s),
                    Ok(preview) => self.whole_backup(scope, name, &preview.summary),
                }
            }
        }
    }

    fn excerpt(&self, r: Box2, body: &str) {
        crate::view::panel::preferences::paragraph(
            &self.c,
            r,
            body,
            self.style.text_size(14),
            self.p.ink,
            self.style.bold,
            &self.style.font,
        );
    }
    fn recovery_message(&mut self, title: &str, message: &str, saved: bool) {
        self.caption(193, title);
        self.sheet(Box2(240, 232, 626, 213), 13);
        self.excerpt(Box2(259, 252, 588, 161), message);
        if saved {
            self.button(
                Box2(240, 462, 163, 36),
                "打开恢复前副本  ›",
                Op::Recovery(Action::Folder),
            );
        }
        self.button(
            Box2(738, 462, 128, 36),
            "重新查看备份",
            Op::Recovery(Action::Refresh),
        );
    }
    fn versions(&mut self, selection: &Selection) {
        let page = &selection.page;
        let p = self.p;
        let count = page.versions.len();
        self.caption(191, "备份版本");
        self.button(
            Box2(772, 191, 94, 30),
            "刷新版本",
            Op::Recovery(Action::Refresh),
        );
        if page.active >= count {
            return;
        }
        let group = page.active / 3 * 3;
        if count > 3 {
            if group > 0 {
                self.button(
                    Box2(344, 191, 76, 30),
                    "上一组",
                    Op::Recovery(Action::Version(group - 3)),
                );
            }
            if group + 3 < count {
                self.button(
                    Box2(425, 191, 76, 30),
                    "下一组",
                    Op::Recovery(Action::Version(group + 3)),
                );
            }
        }
        let pos = if page.active == 0 {
            format!("最新版本    ·    共 {} 版", grouped(count))
        } else {
            format!(
                "由新到旧    ·    {} / {}",
                grouped(page.active + 1),
                grouped(count)
            )
        };
        self.right(Box2(497, 191, 265, 30), &pos, 13, p.soft);
        for (i, v) in page.versions.iter().enumerate().skip(group).take(3) {
            let x = 240 + ((i - group) * 212) as i32;
            let selected = i == page.active;
            self.choice_plate(
                Box2(x, 224, 202, 55),
                selected,
                Op::Recovery(Action::Version(i)),
            );
            self.text(
                Box2(x + 7, 226, 188, 26),
                &v.day,
                14,
                if selected { p.strong } else { p.ink },
                selected,
                true,
            );
            self.center(
                Box2(x + 7, 251, 188, 24),
                &format!("{}  ·  {}", v.time, v.info),
                13,
                if selected { p.strong } else { p.soft },
            );
        }
    }
    fn backup_items(&mut self, scope: BackupScope, s: &Selection) {
        let p = self.p;
        let items = s.items();
        let count = s.matches.len();
        let unit = if scope == BackupScope::Notes {
            "篇"
        } else {
            "条"
        };
        let filtered = !self.state.options.find.trim().is_empty();
        let caption = if filtered {
            format!("匹配 {} {unit}", grouped(count))
        } else {
            format!("备份内容 · {} {unit}", grouped(count))
        };
        self.caption(284, &caption);
        if count != 0 {
            self.button(
                Box2(409, 284, 102, 30),
                match (filtered, s.all_checked()) {
                    (true, true) => "取消匹配项",
                    (true, false) => "全选匹配项",
                    (false, true) => "取消全选",
                    _ => "全选",
                },
                Op::Recovery(Action::CheckMatches),
            );
        }
        self.text(
            Box2(548, 284, 152, 30),
            "内容预览",
            14,
            p.strong,
            true,
            false,
        );
        self.right(Box2(675, 284, 190, 30), "↑ ↓ 切换预览", 13, p.soft);
        self.sheet(Box2(240, 319, 290, 277), 13);
        self.sheet(Box2(541, 319, 325, 277), 13);
        let start = s.cursor / ROWS * ROWS;
        for (i, &index) in s.matches.iter().enumerate().skip(start).take(ROWS) {
            let item = &items[index];
            let y = 325 + 39 * (i - start) as i32;
            let r = Box2(246, y, 278, 38);
            let hot = self.area(r, Op::Recovery(Action::Check(i)));
            if i == s.cursor {
                self.c.surface(r, p.selected, 8);
            } else if hot {
                self.c.surface(r, p.hover, 8);
            }
            let checked = s.checked.contains(&index);
            self.checkbox(Box2(256, y + 11, 16, 16), checked);
            let width = if item.exists { 187 } else { 232 };
            self.aligned(
                Box2(282, y, width, 38),
                &item.title,
                14,
                if checked { p.strong } else { p.ink },
                DT_LEFT | DT_END_ELLIPSIS,
            );
            if item.exists {
                self.right(Box2(468, y, 45, 38), "同名", 13, p.soft);
            }
        }
        if let Some(&id) = s.matches.get(s.cursor) {
            let item = &items[id];
            let heading = if item.info.is_empty() {
                &item.title
            } else {
                &item.info
            };
            self.aligned(
                Box2(557, 330, 293, 30),
                heading,
                14,
                p.strong,
                DT_LEFT | DT_END_ELLIPSIS,
            );
            self.c.surface(Box2(557, 368, 293, 1), p.line, 0);
            self.excerpt(
                Box2(557, 381, 293, 201),
                if item.detail.trim().is_empty() && !item.info.is_empty() {
                    &item.title
                } else if item.detail.trim().is_empty() {
                    "没有文字内容"
                } else {
                    &item.detail
                },
            );
            if count > ROWS {
                self.c.surface(Box2(255, 561, 260, 1), p.line, 0);
                if start > 0 {
                    self.button(
                        Box2(248, 563, 82, 30),
                        "上一页",
                        Op::Recovery(Action::Move(-(ROWS as isize))),
                    );
                }
                self.center(
                    Box2(337, 563, 96, 30),
                    &format!(
                        "{} / {}",
                        grouped(start / ROWS + 1),
                        grouped(count.div_ceil(ROWS))
                    ),
                    13,
                    p.soft,
                );
                if start + ROWS < count {
                    self.button(
                        Box2(440, 563, 82, 30),
                        "下一页",
                        Op::Recovery(Action::Move(ROWS as isize)),
                    );
                }
            }
        } else {
            self.center(
                Box2(250, 412, 270, 44),
                if filtered {
                    "没有匹配的内容"
                } else {
                    "此版本没有条目"
                },
                14,
                p.soft,
            );
            self.center(Box2(555, 412, 297, 44), "暂无预览", 14, p.soft);
        }
        let selected = s.checked.len();
        let overwritten = s.overwrites().count();
        let status = if overwritten > 0 {
            format!(
                "已选 {} 篇，覆盖 {} 篇同名便笺",
                grouped(selected),
                grouped(overwritten)
            )
        } else {
            format!("已选 {} {unit}", grouped(selected))
        };
        self.label(Box2(242, 611, 283, 36), &status, 14, p.ink);
        let button = Box2(737, 611, 129, 36);
        if selected == 0 {
            self.c.plate(button, p.card, p.line, 8);
            self.center(button, "恢复所选", 14, p.soft);
        } else {
            self.button(
                Box2(623, 611, 104, 36),
                "清空选择",
                Op::Recovery(Action::Clear),
            );
            self.primary(button, "恢复所选", Op::Recovery(Action::Review));
        }
        self.label(
            Box2(242, 653, 623, 27),
            if scope == BackupScope::Notes {
                "同名便笺会被覆盖，未选便笺、草稿和回收站保留。"
            } else {
                "合并所选收藏和标签，保留现有内容。不会更改剪藏历史和独立位置。"
            },
            13,
            p.soft,
        );
    }
    fn backup_line(&mut self, y: i32, key: &str, value: &str) {
        self.label(Box2(258, y, 117, 51), key, 15, self.p.ink);
        self.right(Box2(383, y, 464, 51), value, 14, self.p.soft);
    }
    fn whole_backup(&mut self, scope: BackupScope, name: &str, summary: &str) {
        self.caption(287, "恢复范围");
        self.card(324, 153);
        self.backup_line(324, "恢复方式", &format!("整体恢复{name}"));
        self.backup_line(375, "备份内容", summary);
        let stats = scope == BackupScope::Stats;
        self.backup_line(
            426,
            "将会替换",
            if stats {
                "本机统计、迁移记录和词频库"
            } else {
                "快捷键、固定项、界面偏好和清理设置"
            },
        );
        self.note(
            483,
            if stats {
                "仅可恢复同一资料组、同一设备的快照，备份之后的统计将被覆盖。"
            } else {
                "保留能读取的主面板使用记录、剪藏标签索引、便笺状态和文匣样式。"
            },
        );
        self.primary(
            Box2(737, 544, 129, 36),
            "整体恢复",
            Op::Recovery(Action::Review),
        );
    }
    fn confirm_backup(&mut self, scope: BackupScope, name: &str, s: &Selection, yes: bool) {
        let (Some(v), Ok(preview)) = (s.page.versions.get(s.page.active), &s.page.preview) else {
            return;
        };
        let effect = match scope {
            BackupScope::Wenxia => {
                format!(
                    "合并所选的 {} 条收藏和标签，保留现有内容",
                    grouped(s.checked.len())
                )
            }
            BackupScope::Notes => format!(
                "恢复 {} 篇便笺，其中 {} 篇覆盖同名文件",
                grouped(s.checked.len()),
                grouped(s.overwrites().count())
            ),
            BackupScope::Settings => format!("整体替换个人设置，{}", preview.summary),
            _ => format!("整体替换迹录，{}", preview.summary),
        };
        self.caption(193, &format!("确认恢复{name}"));
        let extra = if selective(scope) { 51 } else { 0 };
        self.card(230, 153 + extra);
        self.backup_line(
            230,
            "备份版本",
            &format!("{}  {}    ·    {}", v.day, v.time, v.info),
        );
        self.backup_line(281, "恢复内容", &effect);
        if selective(scope) {
            let mut titles = s
                .checked
                .iter()
                .take(3)
                .map(|&i| preview.items[i].title.as_str())
                .collect::<Vec<_>>()
                .join("、");
            if s.checked.len() > 3 {
                titles.push('…');
            }
            self.backup_line(
                332,
                if scope == BackupScope::Notes {
                    "所选便笺"
                } else {
                    "所选收藏"
                },
                &titles,
            );
        }
        self.backup_line(
            332 + extra,
            "恢复前副本",
            "先完整保存当前资料，副本不随自动备份轮换",
        );
        self.note(
            396 + extra,
            if scope == BackupScope::Settings {
                "请先保存并关闭便笺和窗序。确认后将暂停记录，恢复完成后自动重启。"
            } else {
                "请先保存并关闭便笺。确认后 SpaceTome 将暂停记录，恢复完成后自动重启。"
            },
        );
        let cancel = Box2(570, 462 + extra, 107, 37);
        let apply = Box2(692, 462 + extra, 174, 37);
        if yes {
            self.button(cancel, "取消", Op::Back);
            self.primary(apply, "确认恢复并重启", Op::Recovery(Action::Apply));
        } else {
            self.primary(cancel, "取消", Op::Back);
            self.button(apply, "确认恢复并重启", Op::Recovery(Action::Apply));
        }
    }
}
