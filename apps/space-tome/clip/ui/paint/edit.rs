//! Edits and confirmations use the existing work area. There is no modal
//! scrim. The selected row, scope of removal and return path stay visible.
use super::*;

impl State {
    pub(super) fn task(&self, c: &mut Canvas, b: i32, p: Prompt) {
        let B(x, y, w, h) = self.task_box(b);
        let title;
        let subtitle;
        let (name, desc, second, ok, icon) = match p {
            Prompt::Label(id) => (
                if id == 0 {
                    "新建收藏标签"
                } else {
                    "重命名标签"
                },
                "在主面板搜索标签名可以直接进入文匣。",
                "",
                "保存",
                "\u{e8ec}",
            ),
            Prompt::RemoveLabel(id) => {
                subtitle = format!("「{}」", self.label_name(id));
                (
                    "移除标签",
                    subtitle.as_str(),
                    "标签下的内容仍保留在文匣中。",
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
            Prompt::NewGroup => (
                "新建分组",
                "输入分组名称，便于整理历史内容。",
                "",
                "创建",
                "\u{e8b7}",
            ),
            Prompt::Rename(_) => (
                "修改标题",
                "只修改显示名称，原文和粘贴内容保持不变。",
                "",
                "保存",
                "\u{e70f}",
            ),
            Prompt::Delete => {
                let (action, detail) = self.remove_text();
                let count = self.batch.removal.as_ref().map_or(0, |(_, ids)| ids.len());
                title = format!("{action}  ·  {count} 条");
                let (button, warning) = match self.history.query.shelf {
                    Shelf::History => ("删除", "删除后无法撤销。"),
                    Shelf::Group(_) => ("移出", ""),
                    Shelf::Slots => ("清空", ""),
                    _ => ("移除", "请确认选中范围。"),
                };
                (title.as_str(), detail, warning, button, "\u{e74d}")
            }
            Prompt::RemoveGroup(g) => {
                let group = self
                    .history
                    .page
                    .groups
                    .iter()
                    .find(|v| v.0 == g)
                    .map_or("", |v| v.1.as_str());
                subtitle = format!("「{group}」");
                (
                    "移除分组",
                    subtitle.as_str(),
                    "原有历史记录和文匣内容会保留。",
                    "移除",
                    "\u{e74d}",
                )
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
            Prompt::RemoveGroup(_) | Prompt::RemoveLabel(_) | Prompt::Delete | Prompt::Slot(..)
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
        c.rect(B(a + 140, y, w - a - 140, 70), WHITE, 0);
        c.rect(B(a + 141, y, w - a - 141, 1), RULE, 0);
        c.text(
            B(a + 155, y, w - a - 367, 68),
            if tab == Tab::Emoji {
                "清空最近使用的表情？"
            } else {
                "清空最近使用的符号？"
            },
            14,
            INK,
            true,
        );
        c.button(B(w - 204, y + 16, 82, 37), Op::Cancel, "取消", false);
        c.button(B(w - 111, y + 16, 88, 37), Op::Ok, "清空", true);
    }
}
