//! Two-column clipboard, using the same colors as other SpaceTome tools.
mod canvas;
mod collection;
mod content;
mod edit;
mod history;
mod information;
mod menu;
mod picker;
mod preferences;
mod preview;
mod sidebar;
use super::layout::FOOTER;
use super::*;
use canvas::Canvas;
use space_platform::{gdi::Layer, gdiplus::Graphics};
use space_theme::Finish;

// Palette roles resolved at paint time, including visible window theme changes.
const LIGHT: u32 = 0;
const PANEL: u32 = 1;
const TEAL: u32 = 2;
const INK: u32 = 3;
const MUTED: u32 = 4;
const RULE: u32 = 5;
const SELECT: u32 = 6;
const WHITE: u32 = 7;
const PRIMARY: u32 = 8;
const ON_PRIMARY: u32 = 9;
const HOVER: u32 = 10;
const BAR: u32 = 11;
const AMBER: u32 = 12;
const LINK: u32 = 13;
const DANGER: u32 = 14;
const RIM: u32 = 15;
const ALERT: u32 = 16;
pub(super) fn theme() -> space_theme::Palette {
    crate::view::appearance::colors(space_theme::Module::Clip)
}
use space_core::{display::binary_size as bytes, grouped};
impl State {
    pub(super) fn render(&self, output: HDC) -> Vec<(B, Op)> {
        if self.w == 0 {
            return Vec::new();
        }
        let r = B(0, 0, self.w, self.h).rect(self.s);
        let layer = if output == 0 {
            None
        } else {
            Layer::new(output, r.right + 2, r.bottom + 2)
        };
        let dc = layer.as_ref().map_or(output, Layer::raw);
        let p = theme();
        let prefs = crate::clip::settings();
        let mut c = Canvas::new(dc, self.s, self.style.clone(), p, self.hot);
        let (a, b) = self.sides();
        let (w, h) = (self.w, self.h);
        c.rect(B(0, 0, w + 2, h + 2), WHITE, 0);
        if p.tactile() {
            c.rect(B(a, 0, w - a + 2, h + 2), p.paper, 0);
            c.finish(B(0, 0, a, h + 2), Finish::Maple, 0);
            c.finish(B(5, 54, a - 10, h - 62), Finish::Inset, 10);
            c.rect(B(8, 58, a - 16, h - 70), BAR, 9);
            c.finish(B(a, 0, w - a + 2, 60), Finish::Maple, 0);
        } else if let Some(surface) = p.surface(h).filter(|_| dc != 0) {
            space_platform::gdi::gradient(dc, B(0, 0, a, h + 2).rect(self.s), surface, 0);
        } else {
            c.rect(B(0, 0, a, h + 2), BAR, 0);
        }
        c.rect(B(a - 1, 0, 1, h), RULE, 0);
        if self.settings {
            self.preference_nav(&mut c, a);
        } else {
            self.sidebar(&mut c, a);
        }
        self.toolbar(&mut c, a);
        if self.settings {
            self.preferences(&mut c, a, &prefs);
        } else if let Some(Prompt::Phrase(_)) = self.editor.prompt {
            self.phrase_view(&mut c, self.phrase_box(a));
        } else if let Some(p) = self
            .editor
            .prompt
            .filter(|p| !matches!(p, Prompt::ClearRecent(_)))
        {
            // The sidebar can open a group editor without leaving a character tab.
            self.task(&mut c, b, p);
        } else if let Some(p) = &self.picker {
            self.palette(&mut c, a, p);
            if let Some(Prompt::ClearRecent(tab)) = self.editor.prompt {
                self.recent_confirmation(&mut c, a, tab);
            }
        } else {
            self.list(&mut c, a, prefs.recording);
            if self.multiple() {
                self.batch_view(&mut c, a);
            }
        }
        c.rect(B(a, h - FOOTER, w - a, FOOTER), LIGHT, 0);
        c.rect(B(a, h - FOOTER, w - a, 1), RULE, 0);
        let dragging = self.drag_tip();
        let status = if let Some(tip) = dragging.as_deref() {
            tip
        } else if !self.status.is_empty() {
            &self.status
        } else if self.menu.is_some() {
            self.menu_hint()
        } else if let Some(p) = self.editor.prompt {
            match p {
                Prompt::Phrase(_) => "Ctrl + S 或 Ctrl + Enter  保存     Esc  取消",
                Prompt::Label(_) | Prompt::CollectNew => "Tab 切换图标    Enter 保存    Esc 取消",
                p if p.has_field() => "Enter  保存     Esc  取消",
                _ => "Enter  确认     Esc  取消",
            }
        } else if self.settings && self.prefs.editing() {
            if self.prefs.confirming() || self.prefs.draft().is_some() {
                "Enter  确认更改     Esc  取消"
            } else {
                "Delete  清空键位     Esc  取消"
            }
        } else if self.information() {
            if self.prefs.section == Section::Storage {
                "滚轮翻阅    Enter  管理容量与备份    Esc  返回剪藏"
            } else {
                "滚轮或翻页键翻阅    Esc  返回剪藏"
            }
        } else if self.settings {
            "Esc  返回剪藏"
        } else if let Some(p) = &self.picker {
            match p.tab {
                Tab::Emoji if w - a < 500 && p.variants.is_none() => {
                    "单击输入     右键选肤色     Ctrl + C  复制"
                }
                Tab::Emoji if p.variants.is_none() => {
                    "单击输入     右键选中或选择肤色     Ctrl + C  复制"
                }
                Tab::Emoji => "单击输入     Ctrl + C  复制     Esc  返回",
                Tab::Kaomoji => "单击输入     右键管理     Ctrl + N  添加颜文字",
                Tab::Symbols => "单击输入     右键选中     Ctrl + C  复制",
            }
        } else if self.history.load_failed {
            "剪藏暂时不可用，请检查本地数据服务"
        } else if self.history.page.import_failed {
            "文匣导入失败，原资料已保留，可重新打开文匣重试"
        } else if self.history.page.index_failed {
            "文匣已保存，主面板分组索引待更新"
        } else if self.multiple() {
            "拖出或 Enter 批量粘贴     Esc  取消多选"
        } else if self.history.query.shelf.collection() {
            "Ctrl + N  新建短语     Enter  粘贴"
        } else if !prefs.recording {
            "记录已暂停，可在剪藏设置中开启"
        } else {
            "Ctrl 多选     Shift 连选     Enter 粘贴"
        };
        let show = self.list_view()
            && dragging.is_none()
            && self.status.is_empty()
            && self.menu.is_none()
            && !self.history.load_failed
            && !self.history.page.import_failed
            && !self.history.page.index_failed;
        if show {
            self.summary_bar(&mut c, a, &prefs);
        } else {
            c.text(
                B(a + 15, h - FOOTER, w - a - 30, FOOTER),
                status,
                13,
                if self.status.is_empty() && dragging.is_none() {
                    MUTED
                } else {
                    TEAL
                },
                false,
            );
        }
        if self.editor.prompt.is_none() && !self.settings {
            if c.hit(B(a - 4, 6, 9, h - 12), Op::Divider) || self.splitting == Some(Op::Divider) {
                c.rect(B(a - 2, 6, 3, h - 12), TEAL, 1);
            }
            c.rect(B(a - 2, h / 2 - 15, 3, 30), RIM, 2);
        }
        if self.editor.prompt.is_some() {
            c.hits.retain(|(_, op)| op.allowed_in_prompt());
        }
        if let Some(m) = &self.menu {
            self.action_list(&mut c, m);
        }
        if layer.is_some() {
            unsafe {
                BitBlt(output, 0, 0, r.right + 1, r.bottom + 1, dc, 0, 0, SRCCOPY);
            }
        }
        c.hits
    }
    fn toolbar(&self, c: &mut Canvas, a: i32) {
        let w = self.w;
        if self.settings {
            c.text(
                B(a + 28, 0, w - a - 201, 60),
                self.prefs.section.title(),
                21,
                INK,
                true,
            );
        } else if self.editor.prompt.is_some() {
            let title = match self.editor.prompt {
                Some(Prompt::Phrase(0)) => "新建文匣短语",
                Some(Prompt::Phrase(_)) => "编辑短语",
                Some(Prompt::Face(..)) => "颜文字",
                Some(Prompt::Label(_) | Prompt::CollectNew) => "文匣",
                Some(Prompt::ClearRecent(tab)) => tab.title(),
                Some(Prompt::Start) => "剪藏设置",
                _ if self.history.query.shelf.collection() => "文匣",
                _ if self.history.query.shelf == Shelf::Slots => "独立存储",
                _ => "历史记录",
            };
            c.text(B(a + 26, 0, w - a - 201, 60), title, 20, INK, true);
        } else {
            let field = self.search_box(a);
            let outer = B(a + 12, 11, self.pin_x() - a - 59, 38);
            c.border(
                outer,
                LIGHT,
                if unsafe { GetFocus() } == self.controls.search {
                    TEAL
                } else {
                    RULE
                },
                10,
            );
            c.hit(outer, Op::Focus);
            c.icon(B(outer.0 + 4, 10, 29, 40), "\u{e721}", 15, MUTED);
            if self.term().is_empty() && unsafe { GetFocus() } != self.controls.search {
                let text = match self.picker.as_ref().map(|p| p.tab) {
                    Some(Tab::Emoji) => "搜索表情或关键词",
                    Some(Tab::Kaomoji) => "搜索颜文字、心情或动作",
                    Some(Tab::Symbols) => "搜索符号、名称或编码",
                    None if self.history.query.shelf.collection() => "搜索文匣、分组或来源",
                    None => "搜索内容、来源或分组",
                };
                let compact = outer.2 < 332;
                c.text(
                    B(field.0, 10, field.2 - if compact { 0 } else { 36 }, 40),
                    if outer.2 < 235 { "搜索" } else { text },
                    14,
                    MUTED,
                    false,
                );
                if !compact {
                    let key = B(outer.0 + outer.2 - 78, 17, 68, 26);
                    if theme().tactile() {
                        c.finish(key, Finish::Ivory, 5);
                    } else {
                        c.border(key, WHITE, RULE, 5);
                    }
                    c.center(key, "Ctrl + F", 12, MUTED, false);
                }
            } else if !self.term().is_empty() {
                c.glyph(
                    B(outer.0 + outer.2 - 34, 15, 30, 30),
                    Op::Clear,
                    "\u{e711}",
                    MUTED,
                );
            }
        }
        let x = self.pin_x();
        let gear = B(x - 40, 13, 34, 34);
        if self.editor.prompt.is_some() {
            c.icon(gear, "\u{e713}", 15, RIM);
        } else if self.settings {
            c.glyph(gear, Op::ClosePrefs, "\u{e713}", TEAL);
        } else {
            c.glyph(gear, Op::Prefs, "\u{e713}", MUTED);
        }
        c.window_pin(B(x, 13, 34, 34), self.pinned);
        if self.pinned {
            c.glyph(B(w - 114, 13, 32, 34), Op::Minimize, "\u{e921}", MUTED);
            c.glyph(
                B(w - 79, 13, 32, 34),
                Op::Maximize,
                if unsafe { IsZoomed(self.hwnd()) } != 0 {
                    "\u{e923}"
                } else {
                    "\u{e922}"
                },
                MUTED,
            );
            c.glyph(B(w - 44, 13, 32, 34), Op::Hide, "\u{e8bb}", MUTED);
        }
        c.rect(B(a, 59, w - a, 1), RULE, 0);
    }
}
