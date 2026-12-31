//! Edits and confirmations use the existing work area. There is no modal
//! scrim. The selected row, scope of removal and return path stay visible.
use super::*;

impl State {
    pub(super) fn task(&self, c: &mut Canvas, b: i32, p: Prompt) {
        let B(x, y, w, h) = self.task_box(b);
        let title;
        let subtitle;
        let (name, desc, second, ok, icon) = match p {
            Prompt::Face(op, i, choice) => {
                let Some(picker) = self.picker.as_ref() else {
                    return;
                };
                let group = picker.group_name(i + 1);
                subtitle = match op {
                    Manage::New => "输入分组名称，最多 24 个字符。".to_owned(),
                    Manage::Rename => format!("为「{group}」重新命名，最多 24 个字符。"),
                    Manage::Remove => format!("删除空分组「{group}」？"),
                    Manage::Add => format!("添加到「{group}」，请输入一行颜文字，最多 64 个字符。"),
                    Manage::Delete => format!("从「{group}」删除这个颜文字？"),
                    Manage::Restore => {
                        "恢复所有已删除的内置颜文字，保留自建分组和添加的内容。".to_owned()
                    }
                };
                let (ok, icon) = match op {
                    Manage::Delete | Manage::Remove => ("删除", "\u{e74d}"),
                    Manage::Restore => ("恢复", "\u{e777}"),
                    Manage::Add => ("添加", "\u{e710}"),
                    _ => ("保存", "\u{e8ec}"),
                };
                (
                    op.label(),
                    subtitle.as_str(),
                    if op == Manage::Delete {
                        choice.and_then(|c| picker.value(c)).unwrap_or_default()
                    } else {
                        ""
                    },
                    ok,
                    icon,
                )
            }
            Prompt::Label(id) => (
                if id == 0 {
                    "新建文匣分组"
                } else {
                    "重命名分组"
                },
                "在主面板搜索分组名可以直接进入文匣。",
                "",
                "保存",
                "\u{e8ec}",
            ),
            Prompt::RemoveLabel(id) => {
                subtitle = format!("「{}」", self.label_name(id));
                (
                    "移除分组",
                    subtitle.as_str(),
                    "分组下的内容仍保留在文匣中。",
                    "移除",
                    "\u{e74d}",
                )
            }
            Prompt::Start => (
                "开始记录剪藏",
                "从下一次复制开始，原文和图片仅保存在本机。",
                "已配置的剪藏快捷键也会随之生效。",
                "开始记录",
                "\u{e77f}",
            ),
            Prompt::CollectNew => (
                "新建分组并收藏",
                "保存后，所选内容将一起加入新分组。",
                "",
                "收藏",
                "\u{f12b}",
            ),
            Prompt::Delete => {
                let (action, detail) = self.remove_text();
                let count = self.batch.removal.as_ref().map_or(0, |(_, ids)| ids.len());
                title = format!("{action}  ·  {count} 条");
                let (button, warning) = match self.history.query.shelf {
                    Shelf::History => ("删除", "删除后无法撤销。"),
                    Shelf::Group(_) | Shelf::Label(_) => ("移出", ""),
                    Shelf::Slots => ("清空", ""),
                    _ => ("移除", "请确认选中范围。"),
                };
                (title.as_str(), detail, warning, button, "\u{e74d}")
            }
            Prompt::Slot(n, item) => {
                title = format!("{}位置 {n}", if item == 0 { "清空" } else { "替换" });
                (
                    title.as_str(),
                    if item == 0 {
                        "将清空这个位置的内容。"
                    } else {
                        "该位置已有内容，继续将替换原有内容。"
                    },
                    "历史记录和文匣内容中的副本会保留。",
                    if item == 0 { "清空" } else { "替换" },
                    "\u{e8f1}",
                )
            }
            Prompt::Phrase(_) | Prompt::Apps | Prompt::Exclude | Prompt::ClearRecent(_) => return,
        };
        let danger = matches!(
            p,
            Prompt::Face(Manage::Delete | Manage::Remove, ..)
                | Prompt::RemoveLabel(_)
                | Prompt::Delete
                | Prompt::Slot(..)
        );
        c.icon(B(x, y, 29, 40), icon, 19, if danger { ALERT } else { TEAL });
        c.text(B(x + 37, y, w - 37, 40), name, 19, INK, true);
        c.paragraph(B(x, y + 56, w, 61), desc, 14, MUTED);
        if p.has_field() {
            c.border(layout::task_frame(self.task_box(b)), LIGHT, TEAL, 9);
        } else {
            c.paragraph(B(x, y + 121, w, 60), second, 14, MUTED);
        }
        let by = y + h - 48;
        c.rect(B(x, by - 18, w, 1), RULE, 0);
        c.button(B(x + w - 209, by, 89, 38), Op::Cancel, "取消", false);
        c.button(
            B(x + w - 110, by, 110, 38),
            Op::Ok,
            if self.editor.writing { "保存中" } else { ok },
            true,
        );
    }

    pub(super) fn recent_confirmation(&self, c: &mut Canvas, a: i32, tab: Tab) {
        let w = self.w;
        let y = self.h - 112;
        let left = a + Grid::category(a, w, self.category_width);
        c.rect(B(left, y, w - left, 70), WHITE, 0);
        c.rect(B(left + 1, y, w - left - 1, 1), RULE, 0);
        let compact = w - left < 362;
        let top = if compact { y + 34 } else { y + 16 };
        c.fit(
            if compact {
                B(left + 16, y, w - left - 34, 33)
            } else {
                B(left + 9, y, w - left - 217, 68)
            },
            &format!("清空最近{}？", tab.title()),
            14,
            INK,
            true,
            DT_LEFT,
        );
        let height = if compact { 32 } else { 37 };
        c.button(B(w - 204, top, 82, height), Op::Cancel, "取消", false);
        c.button(B(w - 111, top, 88, height), Op::Ok, "清空", true);
    }
}
