//! Layout and hit testing use the same logical rectangles at every DPI.
//! With dc == 0 only targets are collected (before the next WM_PAINT).
mod art;
mod badges;
mod dashboard;
mod landscape;
#[cfg(test)]
pub(super) use landscape::active_opening;
pub(super) use landscape::{camera, end_opening, scenery};
mod preferences;
mod results;
mod table;
mod web_icons;
use super::*;
use crate::view;
use actions::{disabled, mode_commands};
pub(super) use art::blend;
pub(super) use art::release;
use art::{glyph, mountains, Symbol};
use badges::Mark;
use space_theme::icons::Brand;
use space_theme::Finish;

pub(in crate::view::panel) use space_theme::{palette, Palette};

// The main search EDIT owns a solid strip. Dashboard plots and controls
// sample the same remaining area even when a status line grows the window.
const HEADER_BOTTOM: i32 = 69;
struct Painter<'a> {
    state: &'a State,
    c: Canvas,
    p: Palette,
    hits: Vec<Hit>,
    style: Style,
    plan: Option<Vec<desk::art::Part>>,
}
impl State {
    fn painter(&self, dc: HDC) -> Painter<'_> {
        Painter {
            plan: None,
            state: self,
            p: palette(&self.theme),
            hits: Vec::with_capacity(44),
            style: self.typography(),
            c: Canvas::new(dc, self.scale, false),
        }
    }
    pub(super) fn render(&self, dc: HDC) -> Vec<Hit> {
        let mut paint = self.painter(dc);
        paint.paint();
        paint.hits
    }
}
impl Painter<'_> {
    fn area(&mut self, area: Box2, op: Op) -> bool {
        self.hits.push(Hit {
            area,
            op,
            dashboard_entry: false,
            icon: false,
        });
        self.state.hover == Some(op)
    }
    fn text(&mut self, r: Box2, text: &str, px: i32, color: u32, bold: bool, center: bool) {
        if self.c.dc != 0 {
            let numeric =
                text.bytes().next().is_some_and(|c| c.is_ascii_digit()) && text.is_ascii();
            super::super::preferences::ink(
                &self.c,
                r,
                text,
                self.style.text_size(px),
                color,
                if center { DT_CENTER } else { DT_LEFT },
                bold || self.style.bold,
                if numeric {
                    &self.style.digits
                } else {
                    &self.style.font
                },
            );
        }
    }
    fn label(&mut self, r: Box2, text: &str, size: i32, color: u32) {
        self.text(r, text, size, color, false, false)
    }
    fn center(&mut self, r: Box2, text: &str, size: i32, color: u32) {
        self.text(r, text, size, color, false, true)
    }
    /// Content groups do not restart a theme's background. Opaque fills
    /// remain reserved for fields, focus/hover, and floating controls.
    fn group(&self, r: Box2, hot: bool, border: u32, radius: i32) {
        if self.p.continuous() && !hot {
            self.c.plate_pixels(r, None, border, border, radius);
        } else {
            self.c.plate(
                r,
                if hot { self.p.hover } else { self.p.card },
                border,
                radius,
            );
        }
    }
    fn icon_button(&mut self, r: Box2, op: Op, name: &str, px: i32) {
        self.icon_control(r, op, Symbol::Action(name), px);
    }
    fn icon_control(&mut self, r: Box2, op: Op, symbol: Symbol<'_>, px: i32) {
        self.hits.push(Hit {
            area: r,
            op,
            dashboard_entry: false,
            icon: true,
        });
        if !self.c.visible(r) {
            return;
        }
        let underlay = if self.state.page == Page::Settings {
            self.p.settings
        } else if self.state.quick() && self.p.continuous() {
            self.p.sky()
        } else {
            self.p.bar
        };
        let style = self
            .state
            .icon_frame(op)
            .style(self.p, underlay, symbol.role());
        self.c.overlay(r, style.surface, 8, style.opacity);
        let center = |side| Box2(r.0 + (r.2 - side) / 2, r.1 + (r.3 - side) / 2, side, side);
        if let Some(fill) = style.badge {
            self.c
                .surface(center((30. * style.scale).round() as i32), fill, 7);
        }
        art::icon(&self.c, center(px), symbol, style);
    }
    fn button(&mut self, r: Box2, name: &str, op: Op) {
        let active = self.area(r, op);
        if self.p.tactile() {
            let pressed = self.state.down.is_some_and(|d| d.0 == op);
            if pressed {
                self.c.finish(r, Finish::Inset, 8);
            } else {
                self.c
                    .keycap(r, if active { Finish::Mint } else { Finish::Ivory }, 8);
            }
        } else if active {
            self.c.surface(r, self.p.hover, 7);
        } else if self.state.page == Page::Settings
            && r.2 >= 100
            && r.3 >= 31
            && !name.ends_with("›")
        {
            self.c.plate(r, self.p.card, self.p.line, 8);
        }
        if let Some(label) = name.strip_suffix("  ›") {
            self.center(Box2(r.0, r.1, r.2 - 15, r.3), label, 14, self.p.accent);
            glyph(
                &self.c,
                Box2(r.0 + r.2 - 19, r.1 + (r.3 - 14) / 2, 14, 14),
                "next",
                self.p.accent,
            );
        } else {
            let pad = if r.2 >= 75 { 8 } else { 2 };
            self.center(
                Box2(r.0 + pad, r.1, r.2 - 2 * pad, r.3),
                name,
                14,
                self.p.accent,
            );
        }
    }
    fn primary(&mut self, r: Box2, name: &str, op: Op) {
        let active = self.area(r, op);
        if self.p.tactile() {
            self.c.keycap(r, Finish::Teal, 8);
            if active {
                self.c.overlay(r, 0xffffff, 8, 0.08)
            }
        } else {
            self.c
                .surface(r, if active { self.p.accent } else { self.p.strong }, 7);
        }
        self.center(r, name, 14, self.p.on_accent());
    }
    fn toggle(&mut self, r: Box2, value: bool, op: Op) {
        let hot = self.area(r, op);
        if hot {
            self.c.surface(r, self.p.hover, 6);
        }
        let x = r.0 + r.2 - 42;
        let y = r.1 + r.3 / 2 - 10;
        if self.p.tactile() {
            self.c.slide_switch(x, y, value, self.p.strong);
            return;
        }
        self.c.surface(
            Box2(x, y, 36, 20),
            if value {
                self.p.strong
            } else {
                art::blend(self.p.soft, self.p.bar, 0.46)
            },
            10,
        );
        let left = x + if value { 19 } else { 3 };
        self.c.surface(
            Box2(left - 1, y + 3, 16, 16),
            art::blend(self.p.ink, self.p.soft, 0.5),
            8,
        );
        self.c.surface(
            Box2(left - 1, y + 2, 16, 16),
            if value { self.p.on_accent() } else { 0xffffff },
            8,
        );
    }
    fn icon(&mut self, item: &Item, r: Box2, bg: u32) {
        // Source badges extend slightly beyond the bottom right corner.
        let bounds = if matches!(item.source, Source::Web { .. } | Source::SnippetTag { .. }) {
            Box2(r.0, r.1, r.2 + 6, r.3 + 6)
        } else {
            r
        };
        if !self.c.visible(bounds) {
            return;
        }
        let edge = (r.2 as f64 * self.c.s).round() as i32;
        if matches!(
            item.source,
            Source::Tool(catalog::PICK_COLOR | catalog::COLOR_STUDIO)
        ) {
            let px = r.rect(self.c.s);
            unsafe {
                let module =
                    windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
                let icon = LoadImageW(module, 3usize as _, IMAGE_ICON, edge, edge, LR_SHARED);
                if icon != 0
                    && DrawIconEx(
                        self.c.dc, px.left, px.top, icon, edge, edge, 0, 0, DI_NORMAL,
                    ) != 0
                {
                    return;
                }
            }
        }
        if let Some(Some(icon)) = item
            .icon_path()
            .and_then(|path| self.state.icons.images.get(&(path.to_owned(), edge)))
        {
            let px = r.rect(self.c.s);
            if unsafe {
                DrawIconEx(
                    self.c.dc,
                    px.left,
                    px.top,
                    icon.raw(),
                    edge,
                    edge,
                    0,
                    0,
                    DI_NORMAL,
                )
            } != 0
            {
                return;
            }
        }
        let (art, color) = match item.source {
            Source::Tool(id) => {
                let index = match id {
                    frame::SPACE_NOTES_ACTION => Some(1),
                    frame::SPACE_LAYOUT_ACTION => Some(2),
                    frame::JILU_ACTION => Some(3),
                    frame::HELP_ACTION => Some(4),
                    view::MONITOR => Some(6),
                    catalog::SETTINGS => Some(0),
                    _ => None,
                };
                if let Some(i) = index {
                    if self.p.dark {
                        let (kind, ink) = [
                            ("options", self.p.soft),
                            ("note", self.p.strong),
                            ("layout", self.p.blue),
                            ("bars", 0xd0b1da),
                            ("keys", 0xebcb8b),
                            ("grid", self.p.soft),
                            ("monitor", self.p.accent),
                        ][i];
                        return glyph(&self.c, Box2(r.0 + 2, r.1 + 2, r.2 - 4, r.3 - 4), kind, ink);
                    }
                    return symbol(&self.c, i, r, bg);
                }
                match id {
                    catalog::SNIPPETS | catalog::NEW_SNIPPET | catalog::FAVORITES => {
                        ("drawer", self.p.strong)
                    }
                    catalog::CLIP_KEYS => ("keys", self.p.strong),
                    catalog::SNIPPET_PREFS => ("drawer", self.p.strong),
                    catalog::PICK_COLOR | catalog::COLOR_STUDIO => ("palette", self.p.active()),
                    catalog::CLIP
                    | catalog::CLIP_EMOJI
                    | catalog::CLIP_SYMBOLS
                    | catalog::CLIP_KAOMOJI => ("drawer", self.p.strong),
                    catalog::MIXER => ("mix", self.p.strong),
                    view::APP_NETWORK | view::APP_HISTORY | catalog::TRAFFIC | catalog::ADAPTER => {
                        ("network", self.p.strong)
                    }
                    catalog::MACHINE | catalog::DISPLAY => ("monitor", self.p.blue),
                    catalog::SITE => ("world", self.p.accent),
                    catalog::FILES => ("folder", self.p.warning(0xb38237)),
                    catalog::STORAGE => ("database", self.p.strong),
                    catalog::HOTKEY | catalog::KEY_MODES => ("keys", self.p.blue),
                    catalog::WRITING => ("pen", self.p.blue),
                    catalog::CLIP_STATS => ("drawer", self.p.blue),
                    catalog::SOUND_HISTORY => ("mix", self.p.blue),
                    view::APPEARANCE => ("palette", self.p.strong),
                    view::KEY_VIEW => ("bars", self.p.blue),
                    view::SYS_SETTINGS => ("options", self.p.blue),
                    _ => ("today", self.p.strong),
                }
            }
            Source::SnippetTag { badge, .. } => {
                let (ink, tile) = view::wenxia::colors(self.p, badge);
                self.c.surface(r, tile, r.2 / 4);
                // Leave room for the small drawer. The source glyph, like an
                // app icon, scales with the tile independently of label size.
                super::super::preferences::ink(
                    &self.c,
                    Box2(r.0 - 1, r.1 - 1, r.2, r.3),
                    badge.glyph(),
                    (r.2 * 3 + 2) / 5,
                    ink,
                    DT_CENTER,
                    true,
                    space_core::snippets::ICON_FONT,
                );
                return self.source_badge(r, bg, Mark::Drawer);
            }
            Source::Web { .. } => {
                self.web_icon(&item.name, &item.path, r);
                return self.source_badge(r, bg, Mark::Website);
            }
            Source::Disk(true) => ("folder", self.p.warning(0xc69734)),
            Source::Disk(false) => ("note", self.p.blue),
            Source::App(_) => ("grid", self.p.blue),
        };
        glyph(&self.c, r, art, color);
    }
    fn paint(&mut self) {
        let s = self.state;
        let (w, h) = s.dimensions;
        let surface = Box2(0, 0, w, h);
        if self.p.tactile() {
            self.stationery(surface);
        } else if self.p.continuous() {
            // The empty native edit is part of the sky. Other pages keep the
            // same quiet header with no isolated picture or shaded title band.
            let quick = s.quick();
            let sky = if quick { self.p.sky() } else { self.p.bar };
            // A message may add space below the normal home view.
            if !camera(self.p, s).is_some_and(|frame| scenery(&self.c, frame)) {
                self.c.surface(surface, sky, 0);
                let head = if s.page == Page::Settings {
                    0
                } else {
                    HEADER_BOTTOM
                };
                if !quick || s.cfg.show_summary {
                    self.c.glaze(Box2(0, head, w, h - head), self.p, 0);
                }
            } else if !s.issue().is_empty() {
                let y = s.layout().height;
                if h > y {
                    self.c.surface(Box2(0, y, w, h - y), self.p.paper, 0);
                }
            }
        } else if self.p.art != space_theme::Art::Plain && (s.home() || s.page == Page::Settings) {
            if s.page == Page::Settings {
                art::wash(&self.c, Box2(0, 0, 212, h), self.p.art, 2);
            } else {
                art::wash(
                    &self.c,
                    surface,
                    self.p.art,
                    usize::from(s.expanded.is_some()),
                );
            }
        } else {
            self.c.surface(surface, self.p.paper, 0);
        }
        if s.on_desk() {
            self.table();
        } else if s.page == Page::Settings {
            self.options();
        } else {
            self.header();
            if let Some(tab) = s.display() {
                self.dashboard(tab);
            } else if s.home() {
                self.quick();
            } else if s.page == Page::History {
                self.history();
            } else if s.page != Page::Main || s.scope != Scope::Google {
                self.results();
            }
        }
        if !s.issue().is_empty()
            && !(s.page == Page::Settings && s.options.section == Section::Keys && !s.finding())
        {
            let trial = s.preview.as_deref() == Some(s.issue());
            let (paper, ink) = if trial {
                (self.p.card, self.p.strong)
            } else {
                (self.p.danger_fill(), self.p.danger(0x9d4427))
            };
            self.c.surface(Box2(20, h - 42, w - 40, 33), paper, 7);
            self.center(Box2(30, h - 42, w - 60, 33), s.issue(), 14, ink);
        }
        self.c.plate_pixels(
            surface,
            None,
            if self.p.frosted() {
                0xf9ffff
            } else {
                self.p.rim
            },
            self.p.rim,
            19,
        );
    }
    fn header(&mut self) {
        let s = self.state;
        let p = self.p;
        if p.tactile() {
            self.desk_header();
            return;
        }
        let w = s.dimensions.0;
        let r = Box2(13, 13, w - 26, 62);
        if self.p.art == space_theme::Art::Plain {
            self.c.surface(Box2(25, 77, w - 50, 1), p.line, 0);
        } else if !p.continuous() {
            self.c.plate_pixels(
                Box2(13, 15, w - 26, 62),
                Some(art::blend(p.line, p.rim, 0.15)),
                p.line,
                p.line,
                15,
            );
            self.c.plate_pixels(r, Some(p.bar), 0xffffff, p.line, 15);
        }
        if s.pinned {
            pin(&self.c, self.p, 44, 44, 1.2, true, false);
        } else {
            glyph(&self.c, Box2(31, 31, 26, 26), "search", p.accent);
        }
        if self.p.art == space_theme::Art::Hills
            && s.query.is_empty()
            && s.display() != Some(Tab::Today)
        {
            let room = s.toolbar_start() - 367;
            if room >= 100 {
                // Preserve the aspect ratio of the sunrise, including its round sun.
                let width = room.min(266);
                let height = (width * 50 + 133) / 266;
                mountains(
                    &self.c,
                    Box2(350 + room - width, 44 - height / 2, width, height),
                );
            }
        }
        self.c
            .surface(Box2(s.toolbar_start() - 13, 31, 1, 26), p.line, 0);
        if s.top_overview() {
            self.icon_button(
                Box2(s.toolbar_start(), 25, 38, 38),
                Op::ToggleExpand,
                "today",
                22,
            );
        }

        for (i, (op, symbol, px)) in [
            (Op::Files, Symbol::Brand(Brand::Everything), 22),
            (Op::Google, Symbol::Brand(Brand::Google), 22),
            (Op::ToggleHistory, Symbol::Action("history"), 22),
            (Op::Settings, Symbol::Product, 24),
        ]
        .into_iter()
        .enumerate()
        {
            self.icon_control(Box2(w - 194 + i as i32 * 43, 25, 38, 38), op, symbol, px);
        }
    }
    fn home_link(&mut self, r: Box2, name: &str, op: Op) {
        if self.area(r, op) {
            self.c.surface(r, self.p.hover, 8);
        }
        let arrow = Box2(r.0 + r.2 - 22, r.1 + (r.3 - 14) / 2, 14, 14);
        self.right(
            Box2(r.0 + 1, r.1 - 1, r.2 - 27, r.3 + 2),
            name,
            13,
            self.p.soft,
        );
        glyph(&self.c, arrow, "next", self.p.soft);
    }
    fn back_to_home(&mut self) {
        let r = Box2(728, 87, 78, 34);
        let p = self.p;
        let hot = self.area(r, Op::ToggleExpand);
        let filled = hot || p.continuous() || self.p.art == space_theme::Art::Plain;
        let bg = if hot && p.continuous() {
            p.accent
        } else if filled {
            p.strong
        } else {
            p.bar
        };
        let fg = if filled { p.on_accent() } else { p.strong };
        self.c.plate(r, bg, if filled { bg } else { p.line }, 11);
        self.text(r, "‹  返回", 14, fg, true, true);
    }
    fn quick_item(&mut self, i: usize, j: usize, target: Box2, rect: Box2, paper: u32, tint: u32) {
        let s = self.state;
        let p = self.p;
        let row = &s.results.rows[i];
        let offset = if j == 0 { i } else { i - s.results.top };
        let layout = s.layout();
        let mask = s.number_masks()[j];
        let hints =
            s.feedback.active.is_some() && mask != 0 && !(disabled() && mask > prefs::SPACE);
        let active = s.feedback.active == Some(j);
        let hot = self.area(target, Op::Row(i));
        let selected = i == s.results.selected;
        let bg = if selected {
            p.selected
        } else if hot {
            p.hover
        } else {
            paper
        };
        if selected {
            if p.dark {
                // Let the scene show through the selected cell. Only
                // this small tile is blended; the icons stay opaque.
                self.c.tinted_plate(
                    rect,
                    Some(art::blend(bg, p.accent, 0.09)),
                    art::blend(bg, tint, 0.96),
                    art::blend(bg, tint, 0.58),
                    13,
                    193,
                );
            } else {
                self.c.plate(rect, bg, art::blend(bg, p.accent, 0.60), 13);
            }
            if !p.continuous() {
                self.c
                    .surface(Box2(rect.0 + rect.2 / 2 - 12, rect.1, 24, 2), tint, 1);
            }
        } else if hot {
            self.c.surface(rect, bg, 13);
        }
        let side = layout.icon_size(j == 1);
        let compact = side == 32;
        let icon = Box2(
            rect.0 + (rect.2 - side) / 2,
            rect.1 + if compact { 5 } else { 9 },
            side,
            side,
        );
        self.icon(row, icon, bg);
        if hints && offset < 10 {
            let edge = if compact { 18 } else { 21 };
            let badge = Box2(icon.0 - edge + 4, icon.1 - 3, edge, edge);
            let fill = if active { p.strong } else { p.field };
            self.c
                .plate(badge, fill, if active { p.strong } else { p.rim }, 6);
            self.text(
                badge,
                &((offset + 1) % 10).to_string(),
                if compact { 12 } else { 13 },
                if active { p.on_accent() } else { p.soft },
                true,
                true,
            );
        }
        let top = if compact { 38 } else { 51 };
        self.item_name(
            Box2(rect.0 + 2, rect.1 + top, rect.2 - 4, rect.3 - top - 2),
            &row.name,
            15,
            DT_CENTER,
        );
        if let Some((_, after)) = s.drop_at.filter(|(index, _)| *index == i) {
            self.c.surface(
                Box2(
                    rect.0 + if after { rect.2 + 1 } else { -4 },
                    rect.1 + 4,
                    3,
                    rect.3 - 8,
                ),
                p.accent,
                2,
            );
        }
    }
    fn quick(&mut self) {
        let s = self.state;
        let p = self.p;
        let rows = &s.results.rows;
        let layout = s.layout();
        let w = layout.width;
        let glass = self.p.frosted();
        let white = self.p.art == space_theme::Art::Plain;
        for (j, (name, kind, page)) in [
            ("最近使用", "clock", Page::Recent),
            ("已固定", "pin", Page::Pins),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(section) = (if j == 0 { layout.recent } else { layout.pins }) else {
                continue;
            };
            let y = section.1;
            let paper = if glass {
                [0xf2f7ff, 0xf5f9ff][j]
            } else {
                p.card
            };
            let tint = [p.strong, p.blue][j];
            if !white && !p.continuous() {
                self.c.plate_pixels(
                    section,
                    Some(paper),
                    0xffffff,
                    if glass { 0xffffff } else { p.line },
                    15,
                );
            } else if white && j > 0 {
                self.c.surface(Box2(26, y - 5, w - 52, 1), p.line, 0);
            }
            let hot = self.area(Box2(23, y + 2, 144, 34), Op::Browse(page));
            glyph(
                &self.c,
                Box2(30, y + 10, 17, 17),
                kind,
                if p.dark { tint } else { p.accent },
            );
            self.text(
                Box2(54, y + 1, 109, 35),
                name,
                16,
                if hot { p.accent } else { p.ink },
                true,
                false,
            );
            let mask = s.number_masks()[j];
            let hints =
                s.feedback.active.is_some() && mask != 0 && !(disabled() && mask > prefs::SPACE);
            let active = s.feedback.active == Some(j);
            if hints {
                let label = prefs::key(mask, 0).label();
                let prefix = label.trim_end_matches(" + 数字");
                let bw = prefix.chars().count() as i32 * 9 + 30;
                let tag = Box2(172, y + 5, bw, 25);
                self.c.plate(
                    tag,
                    if active { p.selected } else { paper },
                    if active { tint } else { p.line },
                    7,
                );
                self.text(
                    tag,
                    prefix,
                    13,
                    if active { tint } else { p.soft },
                    active,
                    true,
                );
            }
            let start = if j == 0 { 0 } else { s.results.top };
            let end = if j == 0 { s.results.top } else { rows.len() };
            if s.has_more(layout, j == 1) {
                let page = if end == start { Page::All } else { page };
                let label = if end == start {
                    "全部应用"
                } else if j == 1 {
                    "更多"
                } else {
                    "查看全部"
                };
                self.home_link(Box2(w - 137, y + 4, 111, 29), label, Op::Browse(page));
            }
            if end == start {
                let empty = Box2(26, y + 43, w - 52, 76);
                let active = self.area(empty, Op::Browse(Page::All));
                if active || !p.continuous() {
                    self.c
                        .surface(empty, if active { p.selected } else { p.even }, 12);
                }
                self.center(
                    empty,
                    if j == 1 {
                        "右键应用、网页或工具即可固定到这里"
                    } else if s.index.pending.is_some() {
                        "正在整理应用…"
                    } else {
                        "浏览全部应用与工具  ›"
                    },
                    15,
                    p.soft,
                );
            }
            for offset in 0..(end - start) {
                let i = start + offset;
                let rect = layout.cell(j == 1, offset);
                self.quick_item(i, j, rect, rect, paper, tint);
            }
        }
        if let Some(footer) = layout.footer {
            if white {
                self.c.surface(Box2(26, footer.1, w - 52, 1), p.line, 0);
            }
            self.summary(footer);
            self.home_link(
                Box2(w - 100, footer.1 + (footer.3 - 34) / 2, 78, 34),
                "概览",
                Op::ToggleExpand,
            );
        }
    }
}
