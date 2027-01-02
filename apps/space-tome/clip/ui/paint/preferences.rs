//! The same navigation, field surfaces, keycaps and inline editing model
//! as SpaceTome settings. These rows change only the clip configuration.
use super::*;
use crate::clip::ui::preferences::Confirm;

impl Canvas {
    fn switch(&mut self, area: B, op: Op, on: bool) {
        self.hit(area, op);
        let B(x, y, w, h) = area;
        let b = B(x + (w - 40) / 2, y + (h - 22) / 2, 40, 22);
        self.rect(b, if on { PRIMARY } else { RIM }, 11);
        self.rect(
            B(b.0 + if on { 21 } else { 3 }, b.1 + 3, 16, 16),
            if on { ON_PRIMARY } else { WHITE },
            8,
        );
    }

    fn caps(&mut self, right: i32, mid: i32, text: &str, hot: bool) {
        for (part, area) in view::panel::keycap_layout(text, right, mid, self.style.ui) {
            let B(x, y, w, h) = area;
            let line = if hot { TEAL } else { RIM };
            self.rect(B(x, y + 2, w, h), line, 6);
            self.border(area, if hot { WHITE } else { LIGHT }, line, 6);
            self.fit(
                area,
                part,
                13,
                if hot { TEAL } else { INK },
                true,
                DT_CENTER,
            );
        }
    }
}
impl State {
    pub(super) fn preference_nav(&self, c: &mut Canvas, a: i32) {
        let back = B(12, 17, a - 24, 42);
        if c.hit(back, Op::ClosePrefs) {
            c.rect(back, HOVER, 9);
        }
        c.icon(B(18, 17, 34, 42), "\u{e72b}", 16, TEAL);
        c.text(B(56, 17, a - 67, 42), "返回剪藏", 15, INK, true);
        c.rect(B(20, 75, a - 40, 1), RULE, 0);
        for (y, title) in [(87, "剪藏设置"), (405, "快捷键")] {
            c.text(B(25, y, a - 38, 34), title, 12, MUTED, true);
        }
        for (page, y, glyph) in [
            (Section::General, 123, "\u{e713}"),
            (Section::Scope, 169, "\u{e71d}"),
            (Section::Display, 215, "\u{e890}"),
            (Section::History, 261, "\u{e81c}"),
            (Section::Images, 307, "\u{eb9f}"),
            (Section::Storage, 353, "\u{eda2}"),
            (Section::Keys, 441, "\u{e765}"),
            (Section::Slots, 487, "\u{e8f1}"),
        ] {
            let r = B(11, y, a - 22, 42);
            let hot = c.hit(r, Op::Section(page));
            let on = self.prefs.section == page;
            if hot || on {
                c.rect(r, if on { SELECT } else { HOVER }, 9);
            }
            if on {
                c.rect(B(12, y + 11, 3, 20), TEAL, 2);
            }
            c.icon(B(19, y, 34, 42), glyph, 16, if on { TEAL } else { MUTED });
            c.fit(
                B(53, y, a - 68, 42),
                page.title(),
                14,
                if on { TEAL } else { INK },
                on,
                DT_LEFT,
            );
        }
    }
    pub(super) fn preferences(&self, c: &mut Canvas, a: i32, prefs: &settings::Settings) {
        match self.prefs.section {
            Section::Images | Section::Storage => self.paint_info(c, a),
            Section::General => self.general(c, a, prefs),
            Section::Scope => self.scope(c, a, prefs),
            Section::Display => self.display(c, a, prefs),
            Section::History => self.history_settings(c, a, prefs),
            Section::Keys | Section::Slots => self.key_page(c, a, prefs),
        }
    }
    fn general(&self, c: &mut Canvas, a: i32, prefs: &settings::Settings) {
        let x = a + 26;
        let r = self.w - 26;
        let w = r - x;
        let start = self.editor.prompt == Some(Prompt::Start);
        let area = B(x, 98, w, 96);
        let hover = !start && c.hit(area, Op::Toggle);
        c.border(
            area,
            if hover { HOVER } else { LIGHT },
            if start { TEAL } else { RULE },
            12,
        );
        if start {
            c.text(
                B(x + 19, 109, w - 255, 31),
                "开始记录新复制的内容？",
                15,
                INK,
                true,
            );
            c.text(
                B(x + 19, 141, w - 38, 38),
                if prefs.statistics {
                    "内容仅存本机，迹录按日汇总次数、类型与应用，可在列表设置关闭。"
                } else {
                    "仅保存在本机。已设置的剪藏快捷键会同时生效。"
                },
                13,
                MUTED,
                false,
            );
            c.button(B(r - 225, 106, 90, 36), Op::Cancel, "取消", false);
            c.button(B(r - 123, 106, 108, 36), Op::Ok, "开始记录", true);
        } else {
            c.text(
                B(x + 20, 110, w - 110, 35),
                "记录新复制的内容",
                15,
                INK,
                true,
            );
            c.text(
                B(x + 20, 143, w - 110, 34),
                if prefs.recording {
                    "文字、链接、富文本和图片仅保存在本机。"
                } else {
                    "暂停时仍可使用历史、文匣、表情、符号和颜文字。"
                },
                13,
                MUTED,
                false,
            );
            c.switch(B(r - 73, 117, 54, 58), Op::Toggle, prefs.recording);
        }
        c.text(B(x + 2, 203, 136, 42), "字体与字号", 15, TEAL, true);
        c.label(
            B(x + 138, 203, w - 140, 42),
            &format!("跟随 SpaceTome  ·  {}", self.style.face),
            13,
            MUTED,
            false,
            DT_RIGHT,
        );
        c.border(B(x, 247, w, 120), WHITE, RULE, 12);
        c.rect(B(x + 19, 307, w - 38, 1), RULE, 0);
        for (kind, title, desc, y) in [
            (Size::Ui, "界面字号", "列表、菜单与按钮", 247),
            (Size::Reading, "正文字号", "卡片、预览与短语", 307),
        ] {
            let mid = y + 30;
            c.text(B(x + 20, y, 108, 60), title, 14, INK, true);
            c.text(B(x + 133, y, w - 385, 60), desc, 13, MUTED, false);
            let value = kind.value(prefs);
            let start = r - 219;
            c.border(B(start, mid - 18, 155, 36), LIGHT, RULE, 9);
            for (step, dx, glyph) in [(-1, 0, "\u{e738}"), (1, 113, "\u{e710}")] {
                let rect = B(start + dx + 2, mid - 16, 38, 32);
                if kind.range().contains(&(value + step)) {
                    c.glyph(rect, Op::ResizeType(kind, step), glyph, TEAL);
                } else {
                    c.icon(rect, glyph, 15, RIM);
                }
            }
            c.center(
                B(start + 43, mid - 18, 69, 36),
                &value.to_string(),
                15,
                INK,
                true,
            );
            if value != kind.default_value() {
                c.glyph(
                    B(r - 53, mid - 18, 36, 36),
                    Op::RestoreType(kind),
                    "\u{e72c}",
                    MUTED,
                );
            }
        }
        let resume = B(x, 379, w, 56);
        let hover = c.hit(resume, Op::Resume);
        c.border(resume, if hover { HOVER } else { LIGHT }, RULE, 11);
        c.text(B(x + 19, 379, 172, 56), "恢复上次页面", 14, INK, true);
        c.text(
            B(x + 193, 379, w - 280, 56),
            "1 分钟内重新打开剪藏时生效",
            13,
            MUTED,
            false,
        );
        c.switch(B(r - 73, 379, 54, 56), Op::Resume, prefs.resume);
        let bottom = (self.h - 66).min(674);
        let height = bottom - 447;
        c.border(B(x, 447, w, height), LIGHT, RULE, 12);
        let head = if height >= 98 {
            c.center(B(x + 16, 456, 34, 32), "Aa", 15, TEAL, true);
            c.text(B(x + 55, 456, w - 170, 32), "字号预览", 14, INK, true);
            c.label(B(r - 110, 456, 90, 32), "12:30", 12, MUTED, false, DT_RIGHT);
            43
        } else {
            0
        };
        c.reading(
            B(x + 22, 447 + head, w - 44, (height - head).max(42)),
            "雨停了，河面亮了起来。",
        );
    }

    fn history_settings(&self, c: &mut Canvas, a: i32, p: &settings::Settings) {
        let x = a + 24;
        let w = self.w - x - 24;
        let merge = p.history.deduplicate;
        for (y, op, title, help, on) in [
            (
                94,
                Op::Deduplicate,
                "合并重复内容",
                "内容和格式都相同时，沿用已有记录。更改此项会保留原有历史。",
                merge,
            ),
            (
                213,
                Op::PromoteOnCopy,
                "再次复制时移到最前",
                if merge {
                    "在其他应用或剪藏里再次复制时生效。关闭后，重复内容留在原位。"
                } else {
                    "当前每次复制都会新增一条，排在最前。开启合并后可调整此项。"
                },
                p.history.promote_on_copy,
            ),
        ] {
            let enabled = op == Op::Deduplicate || merge;
            let area = B(x, y, w, 107);
            let hot = enabled && c.hit(area, op);
            c.border(area, if hot { HOVER } else { WHITE }, RULE, 11);
            c.text(
                B(x + 19, y + 9, w - 110, 35),
                title,
                15,
                if enabled { INK } else { MUTED },
                true,
            );
            c.paragraph(B(x + 19, y + 47, w - 110, 55), help, 13, MUTED);
            if enabled {
                c.switch(B(x + w - 78, y + 25, 60, 55), op, on);
            }
        }
        c.text(B(x + 2, 336, w - 4, 38), "快捷粘贴", 15, TEAL, true);
        c.border(B(x, 380, w, 125), LIGHT, RULE, 11);
        c.text(B(x + 19, 390, w - 180, 35), "移到最前", 14, INK, true);
        c.caps(x + w - 18, 408, "Ctrl + Home", false);
        c.paragraph(B(x + 19, 435, w - 38, 65),
            "右键选择「移到最前」可把旧记录提到第 1 条，系统剪贴板保持不变。用数字快捷键粘贴时，前十条的顺序不变。", 13, MUTED);
    }

    fn display(&self, c: &mut Canvas, a: i32, p: &settings::Settings) {
        let x = a + 24;
        let w = self.w - x - 24;
        let r = x + w;
        c.border(B(x, 81, w, 183), WHITE, RULE, 11);
        for (index, (kind, label, unit, delta)) in [
            (Size::Lines, "每条文字最多显示", "行", 1),
            (Size::Height, "图片最大高度", "像素", 20),
            (Size::Delay, "悬停预览延时", "毫秒", 50),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 81 + index as i32 * 61;
            if index > 0 {
                c.rect(B(x + 18, y, w - 36, 1), RULE, 0);
            }
            c.text(B(x + 18, y, w - 280, 61), label, 14, INK, true);
            let value = kind.value(p);
            let left = r - 244;
            c.border(B(left, y + 13, 180, 35), LIGHT, RULE, 8);
            c.center(
                B(left + 33, y + 13, 114, 35),
                &format!("{} {unit}", grouped(value)),
                13,
                INK,
                false,
            );
            for (step, dx, glyph) in [(-delta, 0, "\u{e738}"), (delta, 144, "\u{e710}")] {
                let b = B(left + dx + 1, y + 15, 34, 31);
                let next = (value + step).clamp(*kind.range().start(), *kind.range().end());
                if next != value {
                    c.glyph(b, Op::ResizeType(kind, next - value), glyph, TEAL);
                } else {
                    c.icon(b, glyph, 14, RIM);
                }
            }
            if value != kind.default_value() {
                c.glyph(
                    B(r - 53, y + 13, 36, 35),
                    Op::RestoreType(kind),
                    "\u{e72c}",
                    MUTED,
                );
            }
        }
        c.text(B(x + 2, 278, w - 4, 35), "内容预览", 15, TEAL, true);
        for (i, name) in ["鼠标悬停", "空格键", "仅 F3"].into_iter().enumerate() {
            let width = (w - 16) / 3;
            c.button(
                B(x + i as i32 * (width + 8), 320, width, 36),
                Op::PreviewMode(i as u8),
                name,
                p.preview == i as u8,
            );
        }
        c.fit(
            B(x + 2, 359, w - 4, 34),
            "Alt 切换原文，Ctrl + 滚轮阅读或缩放，Ctrl + Alt + 滚轮切换格式",
            12,
            MUTED,
            false,
            DT_LEFT,
        );
        let b = B(x, 406, w, 101);
        let hot = c.hit(b, Op::Statistics);
        c.border(b, if hot { HOVER } else { LIGHT }, RULE, 11);
        c.text(
            B(x + 18, 414, w - 110, 32),
            "在迹录中统计剪贴板使用情况",
            14,
            INK,
            true,
        );
        c.paragraph(
            B(x + 18, 449, w - 110, 51),
            "记录次数、类型和应用，快捷键粘贴为估算。暂停记录时同步停止统计。",
            13,
            MUTED,
        );
        c.switch(B(r - 78, 423, 60, 55), Op::Statistics, p.statistics);
    }
    fn scope(&self, c: &mut Canvas, a: i32, prefs: &settings::Settings) {
        for excluded in [false, true] {
            let area = self.scope_card(a, excluded);
            let B(x, y, w, h) = area;
            let r = x + w;
            let (op, name, detail, value, editing) = if excluded {
                (
                    Op::Exclude,
                    "排除应用",
                    "不记录这些应用的复制内容，也不接管其剪藏快捷键。",
                    &prefs.excluded,
                    self.editor.prompt == Some(Prompt::Exclude),
                )
            } else {
                (
                    Op::Apps,
                    "历史前十条",
                    "仅影响数字快捷键，其他剪藏功能照常使用。",
                    &prefs.number_apps,
                    self.editor.prompt == Some(Prompt::Apps),
                )
            };
            c.border(area, WHITE, if editing { TEAL } else { RULE }, 12);
            c.text(B(x + 20, y + 7, w - 315, 36), name, 15, INK, true);
            if !excluded {
                for (i, label) in ["避让这些应用", "仅在这些应用"].iter().enumerate() {
                    let on = prefs.only == (i == 1);
                    let b = B(r - 278 + (i as i32 * 130), y + 10, 128, 32);
                    let hot = !on && self.editor.prompt.is_none() && c.hit(b, Op::Only);
                    if on || hot {
                        c.rect(b, if on { SELECT } else { HOVER }, 8);
                    }
                    c.center(b, label, 13, if on { TEAL } else { MUTED }, on);
                }
            }
            c.text(B(x + 20, y + 42, w - 40, 30), detail, 13, MUTED, false);
            if editing {
                c.border(layout::scope_frame(area), LIGHT, TEAL, 8);
                c.text(
                    B(x + 20, y + h - 50, w - 236, 44),
                    "填写进程名，用逗号分隔，可省略 .exe",
                    12,
                    MUTED,
                    false,
                );
                c.button(B(r - 201, y + h - 46, 86, 35), Op::Cancel, "取消", false);
                c.button(B(r - 104, y + h - 46, 87, 35), Op::Ok, "保存", true);
            } else {
                let content = layout::scope_frame(area);
                let hot = c.hit(content, op);
                c.rect(content, if hot { HOVER } else { LIGHT }, 8);
                c.paragraph(
                    B(x + 24, y + 80, w - 48, h - 139),
                    if value.is_empty() {
                        "未指定应用"
                    } else {
                        value
                    },
                    14,
                    if value.is_empty() { MUTED } else { INK },
                );
                c.button(B(r - 126, y + h - 46, 110, 35), op, "编辑列表", false);
                let n = value
                    .split([',', '，', '、', ';', '；', '\n'])
                    .filter(|s| !s.trim().is_empty())
                    .count();
                c.text(
                    B(x + 20, y + h - 50, w - 170, 44),
                    &format!("共 {} 个应用", grouped(n)),
                    12,
                    MUTED,
                    false,
                );
            }
        }
    }
    fn key_page(&self, c: &mut Canvas, a: i32, prefs: &settings::Settings) {
        let x = a + 26;
        let r = self.w - 26;
        let w = r - x;
        let keys = self.key_rows(prefs);
        let defaults = settings::Settings::default();
        let bar = B(x, 92, w, 49);
        c.border(bar, LIGHT, RULE, 10);
        c.hit(B(x, 92, 262, 49), Op::Hotkeys);
        c.text(B(x + 15, 92, 180, 49), "启用剪藏快捷键", 14, INK, true);
        c.switch(B(x + 198, 92, 56, 49), Op::Hotkeys, prefs.hotkeys);
        let count = self.slot_count(prefs);
        let modified = |i: usize| {
            settings::slot_action(i).is_none_or(|(pos, _)| pos <= count)
                && prefs.key(i) != defaults.key(i)
        };
        if (0..prefs.key_count()).any(|i| self.prefs.section.includes(i) && modified(i)) {
            c.button(
                B(r - 235, 99, 110, 34),
                Op::RestoreKeys(false),
                "恢复本类",
                false,
            );
        }
        if (0..prefs.key_count()).any(modified) {
            c.button(
                B(r - 118, 99, 106, 34),
                Op::RestoreKeys(true),
                "恢复全部",
                false,
            );
        }
        self.key_message(c, B(x + 1, 145, w - 2, 39), prefs);
        let slots = self.prefs.section == Section::Slots;
        // Keep row positions stable when the number prefix expands.
        let step = if slots {
            ((self.h - 360) / 6).clamp(35, 58)
        } else {
            ((self.h - 304) / 7).clamp(36, 58)
        };
        let draft = self.prefs.capture() == Some(1);
        let mut y = 186;
        if slots {
            let last = (usize::from(count) - 1) / 3;
            let page = self.prefs.slot_page.min(last);
            let start = page * 3 + 1;
            let end = (start + 2).min(usize::from(count));
            let range = if end == start {
                start.to_string()
            } else {
                format!("{start}–{end}")
            };
            c.fit(
                B(x + 2, y, 180, 36),
                &format!("位置 {range}  /  {count}"),
                14,
                INK,
                true,
                DT_LEFT,
            );
            if page > 0 {
                c.glyph(B(x + 189, y, 35, 34), Op::SlotPage(false), "\u{e76b}", TEAL);
            }
            if page < last {
                c.glyph(B(x + 229, y, 35, 34), Op::SlotPage(true), "\u{e76c}", TEAL);
            }
            if count > 1 {
                c.button(
                    B(r - 259, y, 123, 34),
                    Op::SlotCount(false),
                    "减少末位",
                    false,
                );
            }
            if count < settings::MAX_SLOTS {
                c.button(
                    B(r - 125, y, 125, 34),
                    Op::SlotCount(true),
                    "新增位置",
                    true,
                );
            }
            y += 42;
        }
        for (i, chunk) in keys
            .chunks(if slots { keys.len() / 2 } else { 4 })
            .enumerate()
        {
            let title = match (slots, i == 0) {
                (true, true) => "粘贴独立位置",
                (true, false) => "存入独立位置",
                (false, true) => "打开窗口",
                _ => "历史与粘贴",
            };
            c.text(B(x + 2, y, w - 10, 32), title, 13, TEAL, true);
            y += 32;
            let rows = chunk.len() as i32 + i32::from(draft && chunk.contains(&1));
            c.border(B(x, y, w, step * rows), WHITE, RULE, 11);
            for (pos, &id) in chunk.iter().enumerate() {
                if pos > 0 {
                    c.rect(B(x + 17, y, w - 34, 1), RULE, 0);
                }
                let row = B(x + 3, y + 2, w - 6, step - 4);
                if id == 1 && draft {
                    self.prefix_editor(c, B(row.0, row.1, row.2, step * 2 - 4));
                    y += step;
                } else {
                    self.key_row(c, row, id, prefs.key(id), modified(id));
                }
                y += step;
            }
            y += 4;
        }
    }

    fn key_message(&self, c: &mut Canvas, r: B, prefs: &settings::Settings) {
        let editor = &self.prefs;
        let right = r.0 + r.2;
        if !editor.issue.is_empty() {
            c.text(r, &editor.issue, 13, ALERT, false);
        } else if let Some(action) = editor.confirm {
            let (msg, ok) = match action {
                Confirm::Exchange { index, key, other } => {
                    let from = settings::key_label(other);
                    let label = key.chord(false).label();
                    if prefs.key(index).mods == 0 {
                        (format!("{label} 将从「{from}」移到当前项"), "改用此键")
                    } else {
                        (format!("{label} 已用于「{from}」，交换键位？"), "交换键位")
                    }
                }
                Confirm::Reset { all } => (
                    if all {
                        "恢复全部剪藏快捷键？应用范围保持不变。"
                    } else {
                        "恢复当前分类的快捷键？"
                    }
                    .into(),
                    "确认恢复",
                ),
            };
            c.text(B(r.0, r.1, r.2 - 196, r.3), &msg, 13, TEAL, false);
            c.button(B(right - 191, r.1 + 2, 106, 34), Op::ConfirmKeys, ok, true);
            c.button(B(right - 77, r.1 + 2, 77, 34), Op::StopKeys, "取消", false);
        } else {
            if editor.capture().is_none() {
                if let Some((i, owner)) = self
                    .key_rows(prefs)
                    .iter()
                    .find_map(|&i| prefs.occupied(i).map(|name| (i, name)))
                {
                    c.text(
                        r,
                        &format!(
                            "「{}」与「{owner}」冲突，已暂停前者，请重新设键。",
                            &settings::key_label(i)
                        ),
                        13,
                        ALERT,
                        false,
                    );
                    return;
                }
            }
            let tip = match editor.capture() {
                Some(1) => "点选修饰键或按组合键。1 至 9 对应前九条，0 对应第十条。",
                Some(_) => "按下新组合键即可保存。遇到冲突时会在这里提示。",
                None if !prefs.hotkeys => "剪藏快捷键已关闭，仍可修改键位。",
                None if !prefs.recording => "记录已暂停，表情、符号和颜文字快捷键仍然可用。",
                None => "点击一行修改快捷键，也可以用方向键选择后按回车。",
            };
            c.text(r, tip, 13, MUTED, false);
        }
    }
    fn key_row(&self, c: &mut Canvas, r: B, i: usize, k: Key, modified: bool) {
        let mid = r.1 + r.3 / 2;
        let right = r.0 + r.2 - 50;
        let active = self.prefs.capture() == Some(i);
        let focus =
            self.prefs.focus == Some(i) && self.prefs.capture().is_none() && self.hot.is_none();
        let hot = c.hit(r, Op::Bind(i)) || self.hot == Some(Op::RestoreKey(i));
        if hot || active || focus {
            c.rect(r, if active || focus { SELECT } else { HOVER }, 8);
        }
        let icon = match i {
            0 => "\u{e77f}",
            1 => "\u{e81c}",
            2 => "\u{e8e9}",
            3..=5 => "\u{e8f1}",
            6..=8 => "\u{e74e}",
            9 => "\u{e76e}",
            _ => match settings::slot_action(i) {
                Some((_, true)) => "\u{e74e}",
                Some((_, false)) => "\u{e8f1}",
                _ => "",
            },
        };
        let tile = B(r.0 + 9, r.1, 32, r.3);
        match i {
            10 => c.center(tile, "Ω", 17, TEAL, true),
            11 => c.fit(tile, "^_^", 13, TEAL, true, DT_CENTER),
            _ => c.icon(tile, icon, 16, TEAL),
        }
        let mut label = settings::key_label(i);
        if let Some((pos, false)) = settings::slot_action(i) {
            if self.history.loaded {
                label.push_str(if self.history.page.slot(pos) == 0 {
                    "  ·  空闲"
                } else {
                    "  ·  已存入"
                });
            }
        }
        c.text(
            B(r.0 + 46, r.1, r.2 - 337, r.3),
            &label,
            14,
            if active { TEAL } else { INK },
            active,
        );
        if active {
            let mods = settings::local_modifiers();
            if mods > 0 && mods <= 7 && !self.prefs.confirming() {
                let label = Key { mods, vk: 0 }.chord(true).label().replace("数字", "…");
                c.caps(right, mid, &label, true);
            } else {
                let b = B(right - 160, mid - 16, 160, 32);
                c.rect(b, PRIMARY, 8);
                c.center(
                    b,
                    if self.prefs.confirming() {
                        "等待确认"
                    } else {
                        "请按下组合键"
                    },
                    13,
                    ON_PRIMARY,
                    true,
                );
            }
            c.glyph(
                B(right + 8, mid - 16, 32, 32),
                Op::StopKeys,
                "\u{e711}",
                MUTED,
            );
        } else {
            if k.mods == 0 {
                let b = B(right - 110, mid - 16, 110, 32);
                c.border(b, LIGHT, RULE, 7);
                c.center(
                    b,
                    if hot { "+  添加" } else { "+  未设置" },
                    13,
                    if hot { TEAL } else { MUTED },
                    false,
                );
            } else {
                c.caps(right, mid, &k.chord(i == 1).label(), hot);
            }
            if modified {
                c.glyph(
                    B(right + 8, mid - 16, 32, 32),
                    Op::RestoreKey(i),
                    "\u{e72c}",
                    MUTED,
                );
            }
        }
    }
    fn prefix_editor(&self, c: &mut Canvas, r: B) {
        let d = self.prefs.draft().unwrap_or(Key::OFF);
        c.border(r, LIGHT, RIM, 9);
        let right = r.0 + r.2;
        let top = r.1 + r.3 / 4;
        let mid = r.1 + r.3 * 3 / 4;
        c.icon(B(r.0 + 9, top - 16, 32, 32), "\u{e81c}", 16, TEAL);
        c.text(
            B(r.0 + 46, top - 16, 116, 32),
            settings::KEY_LABELS[1],
            14,
            TEAL,
            true,
        );
        c.switch(
            B(r.0 + 165, top - 17, 58, 34),
            Op::EnableNumbers,
            d.mods != 0,
        );
        let demo = if d.mods == 0 {
            "已停用".into()
        } else {
            format!("第 5 条    {}", d.chord(true).label().replace("数字", "5"))
        };
        c.label(
            B(right - 329, top - 16, 310, 32),
            &demo,
            13,
            MUTED,
            false,
            DT_RIGHT,
        );
        for (i, title) in ["Ctrl", "Alt", "Shift"].iter().enumerate() {
            let bit = 1u8 << i;
            let b = B(r.0 + 16 + 68 * i as i32, mid - 16, 61, 32);
            let on = d.mods & bit != 0;
            let hot = c.hit(b, Op::ToggleModifier(bit));
            c.border(
                b,
                if on { SELECT } else { WHITE },
                if on || hot { TEAL } else { RIM },
                7,
            );
            c.center(b, title, 13, if on { TEAL } else { MUTED }, on);
        }
        c.text(B(r.0 + 224, mid - 16, 106, 32), "＋ 数字", 13, MUTED, false);
        c.button(
            B(right - 195, mid - 16, 82, 32),
            Op::StopKeys,
            "取消",
            false,
        );
        c.button(
            B(right - 104, mid - 16, 88, 32),
            Op::ConfirmKeys,
            "确认",
            true,
        );
    }
}
