//! Both the hit boxes and the rendered policy come from this page. Only
//! settings actions load or save data. Rendering never opens the profile.
use super::*;

fn amount(mib: u32) -> String {
    if mib.is_multiple_of(1024) {
        format!("{} GiB", grouped(mib / 1024))
    } else {
        format!("{} MiB", grouped(mib))
    }
}

impl Painter<'_> {
    pub(super) fn data_options(&mut self) {
        if let Some(scope) = self
            .state
            .options
            .recovery
            .filter(|_| self.state.recovery.applying())
        {
            return self.backup_options(scope);
        }
        if self.state.options.recovery.is_some() {
            self.button(
                Box2(432, 91, 162, 33),
                "返回备份设置",
                Op::Recovery(recovery::Action::Leave),
            );
        } else {
            self.button(Box2(432, 91, 162, 33), "查看备份与恢复  ›", Op::Backups);
        }
        self.button(
            Box2(604, 91, 116, 33),
            "查看容量  ›",
            Op::Command(catalog::STORAGE),
        );
        self.button(Box2(730, 91, 136, 33), "打开资料目录  ›", Op::OpenConfig);
        if let Some(scope) = self.state.options.recovery {
            return self.backup_options(scope);
        }
        self.caption(132, "自动备份");
        let policy = match self.state.options.backups {
            Some(Ok(policy)) => policy,
            Some(Err(())) => {
                return self.note(
                    172,
                    "设置读取失败，请检查 Settings 中的设置文件和本地备份。",
                )
            }
            None => return self.note(172, "合并个人设置后可查看备份规则和调整剪藏容量。"),
        };
        let p = self.p;
        self.right(
            Box2(346, 132, 519, 30),
            "内容有变化时备份，迹录最后一份到期前会续存",
            13,
            p.soft,
        );
        self.backup_table(policy);
        let cadence = format!(
            "迹录每 {STATS_MINUTES} 分钟检查一次，其他资料在启动时及之后每 {PERSONAL_MINUTES} 分钟检查。"
        );
        self.label(Box2(242, 425, 620, 28), &cadence, 13, p.soft);
        self.caption(466, "剪藏自动清理");
        let description = format!("达到上限后，剪藏空闲 {} 秒开始清理", CLEANUP_IDLE_SECONDS);
        self.right(Box2(418, 466, 447, 30), &description, 13, p.soft);
        self.budget_card(policy.limits());
    }

    fn backup_table(&mut self, policy: BackupPolicy) {
        use BackupScope::*;
        self.card(163, 255);
        for (idx, (scope, key, detail)) in [
            (Stats, "迹录", "活动统计和词频"),
            (Wenxia, "文匣", "收藏内容、分组和重点标记"),
            (History, "剪藏历史", "历史记录和全部独立位置"),
            (Settings, "个人设置", "快捷键、固定项和偏好"),
            (Notes, "便笺", "已保存的 Markdown 文档"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 163 + 51 * idx as i32;
            let keep = if !policy.enabled(scope) {
                "不自动备份".to_owned()
            } else {
                match scope.versions() {
                    None => format!("每天最多 1 版 · 保留 {} 天", grouped(STATS_DAYS)),
                    Some(n) if scope == History => {
                        format!("每天最多 1 版 · 最近 {} 版", grouped(n))
                    }
                    Some(n) => format!("最多 {} 版 · 优先保留跨日备份", grouped(n)),
                }
            };
            self.label(Box2(257, y, 99, 51), key, 15, self.p.ink);
            self.label(Box2(365, y, 245, 51), detail, 14, self.p.soft);
            self.right(Box2(612, y, 236, 51), &keep, 14, self.p.ink);
        }
    }

    fn budget_card(&mut self, current: [Cleanup; 2]) {
        let p = self.p;
        let pending = self.state.options.budget;
        let draft = pending.unwrap_or(current);
        self.sheet(Box2(240, 502, 626, 148), 13);
        for (i, name) in ["图片", "文字"].into_iter().enumerate() {
            let y = 508 + 47 * i as i32;
            let edit = draft[i];
            self.label(Box2(256, y, 50, 47), name, 15, p.ink);
            self.label(Box2(305, y, 26, 47), "满", 14, p.soft);
            self.capacity_buttons(331, y + 7, i, edit, Capacity::Limit);
            self.center(Box2(507, y, 27, 47), "/", 16, p.soft);
            self.label(Box2(537, y, 40, 47), "清理", 14, p.soft);
            self.capacity_buttons(579, y + 7, i, edit, Capacity::Amount);
            self.choice(
                Box2(775, y + 7, 73, 34),
                "不限",
                !edit.enabled,
                Op::BudgetUnlimited(i),
            );
        }
        self.c.surface(Box2(257, 603, 592, 1), p.line, 0);
        self.label(
            Box2(256, 605, 380, 44),
            if draft[1].small_text_batch() {
                "超出清理量的旧文字单独清理，保留最新一条"
            } else {
                "文字含富文本、链接和文件路径"
            },
            13,
            p.soft,
        );
        if pending.is_some() {
            self.button(Box2(648, 611, 89, 32), "取消", Op::BudgetCancel);
            self.primary(Box2(749, 611, 99, 32), "应用", Op::BudgetApply);
        } else if current != BackupPolicy::default().limits() {
            self.button(Box2(724, 611, 124, 32), "恢复默认值", Op::BudgetDefault);
        }
        self.label(
            Box2(242, 652, 625, 27),
            "超限后永久删除整条记录，文匣和独立存储中的内容始终保留。",
            13,
            p.soft,
        );
    }

    fn capacity_buttons(&mut self, x: i32, y: i32, i: usize, edit: Cleanup, which: Capacity) {
        let p = self.p;
        let n = match which {
            Capacity::Limit => edit.limit_mib,
            Capacity::Amount => edit.amount_mib,
        };
        self.field(Box2(x, y, 176, 34));
        self.center(
            Box2(x + 35, y + 1, 106, 32),
            &amount(n),
            14,
            if edit.enabled { p.ink } else { p.soft },
        );
        for (dx, key, increase) in [(1, "−", false), (141, "+", true)] {
            let r = Box2(x + dx, y + 1, 34, 32);
            if edit.step(CleanupKind::ALL[i], which, increase) == edit {
                self.center(r, key, 14, p.rim);
            } else {
                self.button(r, key, Op::Budget(i, which, increase));
            }
        }
    }
}
