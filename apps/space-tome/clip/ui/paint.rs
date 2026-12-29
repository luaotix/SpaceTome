//! Native three-column clipboard, using the same colors as other SpaceTome tools.
mod canvas;
mod collection;
mod edit;
mod history;
mod menu;
mod picker;
mod preferences;
use super::layout::FOOTER;
use super::*;
use canvas::Canvas;
use space_platform::{gdi::Layer, gdiplus::Graphics};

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
fn bytes(n: i64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", n as f64 / 1048576.)
    } else {
        format!("{:.2} GiB", n as f64 / 1073741824.)
    }
}
fn category(k: Kind) -> (&'static str, u32, u32) {
    match k {
        Kind::Files => ("\u{e8b7}", AMBER, SELECT),
        Kind::Text => ("\u{e8e4}", TEAL, SELECT),
        Kind::Rich => ("\u{e8a5}", AMBER, SELECT),
        Kind::Link => ("\u{e71b}", LINK, SELECT),
        Kind::Image => ("\u{eb9f}", TEAL, SELECT),
    }
}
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
        if let Some(surface) = p.surface(h).filter(|_| dc != 0) {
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
        } else if let Some(p) = &self.picker {
            self.palette(&mut c, a, p);
            if let Some(Prompt::ClearRecent(tab)) = self.editor.prompt {
                self.recent_confirmation(&mut c, a, tab);
            }
        } else {
            c.rect(B(b, 76, 1, h - 76 - FOOTER), RULE, 0);
            self.list(&mut c, a, b);
            if let Some(p) = self.editor.prompt {
                self.task(&mut c, b, p);
            } else if self.multiple() {
                self.batch_view(&mut c, b);
            } else {
                self.content(&mut c, b, prefs.recording);
            }
        }
        c.rect(B(a, h - FOOTER, w - a, FOOTER), LIGHT, 0);
        c.rect(B(a, h - FOOTER, w - a, 1), RULE, 0);
        let status = if !self.status.is_empty() {
            &self.status
        } else if self.menu.is_some() {
            self.menu_hint()
        } else if let Some(p) = self.editor.prompt {
            match p {
                Prompt::Phrase(_) => "Ctrl + S 或 Ctrl + Enter  保存     Esc  取消",
                p if p.has_field() => "Enter  保存     Esc  取消",
                _ => "Enter  确认     Esc  取消",
            }
        } else if self.settings && self.prefs.editing() {
            if self.prefs.confirming() || self.prefs.draft().is_some() {
                "Enter  确认更改     Esc  取消"
            } else {
                "Delete  清空键位     Esc  取消"
            }
        } else if self.settings {
            "Esc  返回剪藏"
        } else if let Some(p) = &self.picker {
            match p.tab {
                Tab::Emoji if p.variants.is_none() => {
                    "单击输入     右键选中或选择肤色     Ctrl + C  复制"
                }
                Tab::Emoji => "单击输入     Ctrl + C  复制     Esc  返回",
                Tab::Symbols => "单击输入     右键选中     Ctrl + C  复制",
            }
        } else if self.history.load_failed {
            "剪藏暂时不可用，请检查本地数据服务"
        } else if self.history.page.import_failed {
            "旧版短语导入失败，原文件保留。修复后重新打开文匣"
        } else if self.history.page.index_failed {
            "收藏已保存，主面板标签索引待更新"
        } else if self.multiple() {
            "拖出或 Enter 批量粘贴     Esc  取消多选"
        } else if self.history.query.shelf.collection() {
            "Ctrl + N  新建短语     Enter  粘贴"
        } else if !prefs.recording {
            "记录已暂停，可在剪藏设置中开启"
        } else {
            "Ctrl 多选     Shift 连选     Enter 粘贴"
        };
        let storage = if self.w < 975 && self.style.ui < 19 {
            272
        } else {
            315
        };
        c.text(
            B(a + 19, h - FOOTER, w - a - storage - 32, FOOTER),
            status,
            13,
            if self.status.is_empty() { MUTED } else { TEAL },
            false,
        );
        let size = if self.history.load_failed {
            "容量不可用".into()
        } else {
            format!(
                "历史 {} 条  ·  剪藏库 {}",
                self.history.page.history,
                bytes(self.history.page.storage_bytes as i64)
            )
        };
        c.label(
            B(w - storage - 20, h - FOOTER, storage, FOOTER),
            &size,
            13,
            MUTED,
            false,
            DT_RIGHT,
        );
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
                B(a + 28, 0, w - a - 270, 76),
                self.prefs.section.title(),
                21,
                INK,
                true,
            );
        } else if self.editor.prompt.is_some() {
            let title = match self.editor.prompt {
                Some(Prompt::Phrase(0)) => "新建文匣短语",
                Some(Prompt::Phrase(_)) => "编辑短语",
                Some(Prompt::ClearRecent(tab)) => tab.title(),
                Some(Prompt::Start) => "剪藏设置",
                _ if self.history.query.shelf.collection() => "文匣",
                _ if self.history.query.shelf == Shelf::Slots => "独立存储",
                _ => "历史记录",
            };
            c.text(B(a + 26, 0, w - a - 270, 76), title, 20, INK, true);
        } else {
            let field = self.search_box(a);
            let outer = B(field.0 - 40, 17, field.2 + 81, 41);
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
            c.icon(B(outer.0 + 6, 17, 29, 41), "\u{e721}", 15, MUTED);
            if self.term().is_empty() && unsafe { GetFocus() } != self.controls.search {
                let text = match self.picker.as_ref().map(|p| p.tab) {
                    Some(Tab::Emoji) => "搜索表情或关键词",
                    Some(Tab::Symbols) => "搜索符号、名称或编码",
                    None if self.history.query.shelf.collection() => "搜索收藏内容、标签或来源",
                    None => "搜索内容、来源或分组",
                };
                c.text(B(field.0, 17, field.2 - 35, 41), text, 14, MUTED, false);
                let key = B(outer.0 + outer.2 - 78, 24, 67, 27);
                c.border(key, WHITE, RULE, 5);
                c.center(key, "Ctrl + F", 12, MUTED, false);
            } else if !self.term().is_empty() {
                c.glyph(
                    B(outer.0 + outer.2 - 36, 22, 30, 30),
                    Op::Clear,
                    "\u{e711}",
                    MUTED,
                );
            }
        }
        let x = self.pin_x();
        if !self.settings && self.editor.prompt.is_none() {
            c.glyph(B(x - 44, 20, 35, 35), Op::Prefs, "\u{e713}", MUTED);
        }
        if self.pinned {
            c.rect(B(x, 20, 35, 35), SELECT, 8);
        }
        c.glyph(
            B(x, 20, 35, 35),
            Op::Pin,
            if self.pinned { "\u{e77a}" } else { "\u{e718}" },
            if self.pinned { TEAL } else { MUTED },
        );
        if self.pinned {
            c.glyph(B(w - 129, 21, 34, 34), Op::Minimize, "\u{e921}", MUTED);
            c.glyph(
                B(w - 90, 21, 34, 34),
                Op::Maximize,
                if unsafe { IsZoomed(self.hwnd()) } != 0 {
                    "\u{e923}"
                } else {
                    "\u{e922}"
                },
                MUTED,
            );
            c.glyph(B(w - 51, 21, 34, 34), Op::Hide, "\u{e8bb}", MUTED);
        }
        c.rect(B(a, 75, w - a, 1), RULE, 0);
    }
}
