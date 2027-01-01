//! Draw the desk from the same item bounds used to move the objects. Search,
//! live readings, badges, application icons and labels stay native at every DPI.
mod album;
use super::*;
use chrono::Datelike;
use desk::{
    art::{sprite, wood, Art},
    Action, Event, Piece, COLLECTION, OBJECTS,
};

// First bring the box to the centre, then turn the lid through 180°.
const ARRIVAL: f64 = 0.24;
const HINGE: f64 = ARRIVAL + (1. - ARRIVAL) / 2.;

pub(super) fn tool_label(item: &catalog::Item) -> &str {
    match item.source {
        Source::Tool(frame::HELP_ACTION) => "操作表",
        Source::Tool(catalog::PICK_COLOR) => "取色",
        Source::Tool(catalog::COLOR_STUDIO) => "调色",
        _ => &item.name,
    }
}

fn feature(s: &State, index: usize) -> Option<(Art, Op, &str)> {
    let id = s.cfg.featured.get(index)?;
    let item = s.index.lookup.get(id)?;
    let Source::Tool(action) = item.source else {
        return None;
    };
    Some((Art::tool(id), Op::Command(action), tool_label(item)))
}

impl Painter<'_> {
    pub(super) fn turn_page(&mut self) {
        let t = self.state.desk.progress(Event::Page);
        if t >= 1. {
            return;
        }
        let h = (423. * (t * std::f64::consts::FRAC_PI_2).cos()).round() as i32;
        if h < 4 {
            return;
        }
        let edge = 146 + h;
        let c = &self.c;
        c.overlay(Box2(21, 146, 787, h + 9), 0x512913, 10, 0.16);
        c.finish(Box2(17, 144, 794, h), Finish::Ivory, 8);
        for i in 1..12 {
            c.surface(Box2(50, 146 + h * i / 13, 728, 1), 0xe9d4ac, 0);
        }
        c.surface(Box2(21, edge - 3, 786, 2), 0xfff9e6, 1);
        if h > 86 {
            let y = 146 + h / 2;
            let size = 109.min(h / 2);
            desk::art::miniature(c, Art::Calendar, Box2(362, y - size / 2, 104, size), 0, 3);
            if size > 83 {
                self.text(
                    Box2(381, y - 20, 58, 52),
                    &Local::now().day().to_string(),
                    24,
                    0x643221,
                    true,
                    true,
                );
            }
        }
    }
    pub(super) fn stationery(&mut self, area: Box2) {
        let Box2(_, _, w, h) = area;
        if !self.c.visible(area) {
            return;
        }
        let home = self.state.on_desk().then(|| self.state.board());
        let mut plan = None;
        if home.is_some() && !self.state.decorating() && desk::art::cold() {
            // A dry run records the exact object sizes, including rotation
            // and shadow lift. It cannot draw or load artwork.
            let mut probe = self.state.painter(0);
            probe.plan = Some(Vec::new());
            probe.table();
            plan = probe.plan;
        }
        let unfolding =
            self.state.desk_group() == Some(1) && self.state.desk.progress(Event::Open(1)) < HINGE;
        wood(
            &self.c,
            area,
            home,
            plan.as_deref().unwrap_or_default(),
            unfolding,
        );
        // Warm chamfer, edge catchlight and the exposed front of the slab.
        for (i, ink, a) in [
            (0, 0x854523, 0.7),
            (1, 0x9e6235, 0.6),
            (2, 0xb06a37, 0.4),
            (3, 0xffe7bb, 0.5),
        ] {
            self.c.overlay(Box2(i, h - 5 - i, w - i * 2, 5), ink, 2, a);
        }
        if self.state.on_desk() {
            return;
        }
        let settings = self.state.page == Page::Settings;
        let top = if settings { 8 } else { 81 };
        if h > top + 12 {
            let paper = Box2(7, top, w - 14, h - top - 10);
            self.c.plate(
                Box2(8, top + 4, w - 15, h - top - 10),
                0xd8b083,
                0xa37450,
                11,
            );
            self.c.plate(
                Box2(8, top + 2, w - 15, h - top - 10),
                0xffefd1,
                0xe0bc8b,
                11,
            );
            self.c.plate(paper, self.p.paper, 0xfffaec, 11);
            if settings {
                self.c
                    .surface(Box2(8, top + 1, 204, h - top - 12), self.p.settings, 10);
            } else if self.state.display().is_none() {
                for i in (top + 20..h - 14).step_by(36) {
                    self.c.plate(Box2(10, i - 4, 8, 9), 0xc39764, 0xfff9e0, 4);
                    self.c.surface(Box2(11, i - 4, 6, 5), 0x876340, 3);
                }
                let index = match self.state.page {
                    Page::History => 0,
                    Page::Pins => 2,
                    Page::Recent => 3,
                    _ => 1,
                };
                self.c.plate(
                    Box2(w - 19, top + 8, 15, 34),
                    Finish::index(index),
                    0xc9a073,
                    4,
                );
            }
        }
    }
    fn object_hit(&mut self, r: Box2, op: Op) -> i32 {
        self.hits.push(Hit {
            area: r,
            op,
            dashboard_entry: false,
            icon: true,
        });
        if self.state.appearance.settings().motion == space_theme::Motion::Off {
            0
        } else {
            self.state.icon_frame(op).lift()
        }
    }
    fn part(&mut self, art: Art, r: Box2, angle: i16, depth: i32) {
        if let Some(plan) = &mut self.plan {
            plan.push(desk::art::Part(art, r, angle, depth));
        } else if art == Art::Paper && !self.state.on_desk() {
            desk::art::miniature(&self.c, art, r, angle, depth);
        } else {
            sprite(&self.c, art, r, angle, depth);
        }
    }
    pub(super) fn desk_header(&mut self) {
        let w = self.state.dimensions.0;
        if self.state.decorating() {
            self.arrange_header();
            return;
        }
        self.part(Art::Paper, Box2(52, 12, w - 180, 70), 0, 4);
        self.c.surface(Box2(69, 20, w - 216, 48), self.p.bar, 6);
        self.part(Art::Pencil, Box2(11, 46, 84, 20), -58, 4);
        if self.state.pinned {
            pin(&self.c, self.p, 88, 44, 1.1, true, false);
        } else {
            glyph(&self.c, Box2(76, 32, 24, 24), "search", self.p.accent)
        }
        self.c.surface(Box2(w - 287, 29, 1, 28), self.p.line, 0);
        for (i, (op, icon)) in [
            (Op::Files, Symbol::Brand(Brand::Everything)),
            (Op::Google, Symbol::Brand(Brand::Google)),
            (Op::ToggleHistory, Symbol::Action("history")),
        ]
        .into_iter()
        .enumerate()
        {
            self.icon_control(Box2(w - 277 + 43 * i as i32, 25, 38, 38), op, icon, 22);
        }
        let r = Box2(w - 109, 7, 78, 78);
        let lift = self.object_hit(r, Op::Settings);
        self.part(Art::Seal, Box2(r.0, r.1 - lift, r.2, r.3), 6, 4 + lift);
    }
    pub(super) fn table(&mut self) {
        let s = self.state;
        if s.decorating() && s.desk.shelf {
            self.album();
            return;
        }
        let moving = s.desk.dragging.map(|(id, _)| id);
        for &(id, _) in &COLLECTION {
            if s.board().0.contains_key(&id) && moving != Some(id) {
                self.object(id)
            }
        }
        let opened = s
            .desk_group()
            .map(|n| if n == 0 { Piece::Recent } else { Piece::Pins });
        for id in OBJECTS {
            if opened == Some(id) {
                continue;
            }
            if id.visible(&s.cfg) && moving != Some(id) {
                self.object(id)
            }
        }
        if let Some(id) = moving {
            self.object(id)
        }
        if let Some(group) = s.desk_group() {
            // Never leave an actionable object behind an unfolded case.
            self.hits.clear();
            let r = Box2(0, 85, s.dimensions.0, desk::HEIGHT - 85);
            self.area(r, Op::Desk(Action::Close));
            self.c
                .overlay(Box2(0, 0, s.dimensions.0, desk::HEIGHT), 0x40230e, 1, 0.32);
            self.container(group);
        }
        // The child EDIT is always at full opacity. Keep its entire search
        // paper above the dimmed layer, including icons and seal.
        self.desk_header();
    }
    fn object(&mut self, id: Piece) {
        use Piece::*;
        let s = self.state;
        let mut r = s.desk_area(id);
        let mut turn = s.board().0[&id].turn;
        let edit = s.decorating();
        let selected = edit && s.desk.selection == Some(id);
        let dragging = s.desk.dragging.is_some_and(|(p, _)| p == id);
        let picking = Op::Desk(Action::Pick(id));
        let mut lift = if dragging { 9 } else { 0 };
        let t = s.desk.progress(Event::Land(id));
        if t < 1. {
            lift += ((1. - t).powi(2) * 10.).round() as i32;
            turn += ((1. - t) * 5.).round() as i16;
        }
        if !dragging && (selected || edit && s.hover == Some(picking)) {
            self.c.overlay(r, self.p.card, 14, 0.46);
            self.c
                .plate_pixels(r, None, self.p.accent, self.p.strong, 14);
        }
        if edit {
            self.area(r, picking);
        }
        if let Some(n) = id.decoration() {
            r.1 -= lift;
            self.part(
                Art::collection(n),
                r,
                turn,
                if n < 12 { 1 + lift } else { 5 + lift },
            );
            return;
        }
        if id == Summary {
            r.1 -= lift;
            self.part(Art::Paper, r, 0, 4 + lift);
            self.part(Art::Tape, Box2(r.0 + 20, r.1 - 6, 76, 20), -6, 0);
            let from = self.hits.len();
            self.summary(Box2(r.0 + 17, r.1 + 10, r.2 - 37, r.3 - 20));
            if edit {
                self.hits.truncate(from)
            }
            return;
        }
        let (image, op, label) = match id {
            Pins => (Art::Tin, Op::Desk(Action::Open(1)), "已固定"),
            Recent => (Art::Cards, Op::Desk(Action::Open(0)), "最近使用"),
            Calendar => (Art::Calendar, Op::ToggleExpand, "今日概览"),
            Toolkit => (Art::Box, Op::Tab(Tab::Tools), "全部工具"),
            Album => (Art::Album, Op::Desk(Action::Arrange), "布置书桌"),
            Cup => {
                r.1 -= lift;
                self.part(Art::Cup, r, turn, 7 + lift);
                return;
            }
            _ => {
                let Some(entry) = id.slot().and_then(|i| feature(s, i)) else {
                    return;
                };
                entry
            }
        };
        if !edit {
            lift += self.object_hit(r, op);
        }
        let hot = !edit && s.hover == Some(op);
        let Box2(x, y, w, h) = r;
        let art = Box2(x, y - lift, w, h - 27);
        self.part(image, art, turn, 6 + lift);
        if id == Calendar {
            let now = Local::now();
            self.text(
                Box2(x + 10, art.1 + 38, w - 29, 22),
                &format!("{}年{}月", now.year(), now.month()),
                12,
                0x94462f,
                true,
                true,
            );
            self.text(
                Box2(x + 10, art.1 + 57, w - 29, 48),
                &now.day().to_string(),
                30,
                0x493026,
                true,
                true,
            );
        } else if id == Recent {
            self.text(
                Box2(x + 52, art.1 + 102, 55, 22),
                &format!("{:02}", s.results.top),
                13,
                0x704424,
                true,
                true,
            );
        }
        // Captions do not need to compete with the contents of an open
        // container, especially where its lower edge crosses a tool label.
        if s.desk_group().is_some() {
            return;
        }
        let tag = Box2(x, y + h - 25, w, 26);
        if hot {
            let width = (self.style.secondary * label.chars().count() as i32 + 28).min(w);
            self.c.overlay(
                Box2(x + (w - width) / 2, tag.1, width, 25),
                0xfff8df,
                7,
                0.93,
            );
        }
        self.text(
            tag,
            label,
            15,
            if hot { self.p.strong } else { 0x482c17 },
            true,
            true,
        );
    }
    fn arrange_header(&mut self) {
        let w = self.state.dimensions.0;
        let bar = Box2(18, 13, w - 36, 65);
        self.c
            .plate(Box2(18, 16, w - 36, 65), 0x976540, 0x90542d, 13);
        self.c.plate(bar, 0xfff6df, 0xfff9ea, 13);

        self.text(
            Box2(32, 24, 103, 41),
            "布置书桌",
            17,
            self.p.strong,
            true,
            true,
        );
        self.button(
            Box2(143, 25, 124, 39),
            "贴纸与摆件",
            Op::Desk(Action::Shelf),
        );
        if self
            .state
            .desk
            .selection
            .is_some_and(|id| id.decoration().is_some())
        {
            self.button(Box2(285, 25, 68, 39), "左转", Op::Desk(Action::Turn(-15)));
            self.button(Box2(360, 25, 68, 39), "右转", Op::Desk(Action::Turn(15)));
            self.button(Box2(435, 25, 68, 39), "移除", Op::Desk(Action::Remove));
        } else {
            self.center(
                Box2(274, 23, w - 628, 44),
                "拖动桌上的物件来摆放",
                14,
                self.p.soft,
            );
        }
        self.button(
            Box2(w - 343, 25, 138, 39),
            "恢复默认布置",
            Op::Desk(Action::Reset),
        );
        self.button(Box2(w - 196, 25, 71, 39), "取消", Op::Desk(Action::Cancel));
        self.primary(Box2(w - 116, 25, 82, 39), "完成", Op::Desk(Action::Save));
    }
    fn container(&mut self, group: usize) {
        let s = self.state;
        let w = s.dimensions.0;
        let layout = s.layout();
        let pins = group == 1;
        let rows = if pins { layout.rows } else { 1 };
        let std::ops::Range { start, end } = s.desk_rows(group);
        let (name, page) = if pins {
            ("已固定", Page::Pins)
        } else {
            ("最近使用", Page::Recent)
        };
        let elapsed = s.desk.progress(Event::Open(group));
        // The closed tin moves into reach before the lid turns. The hit
        // targets already refer to the final positions during both stages.
        let arriving = pins && elapsed < ARRIVAL;
        let t = if pins {
            ((elapsed - ARRIVAL) / (1. - ARRIVAL)).max(0.)
        } else {
            elapsed
        };
        let extra = self.style.leading().single();
        let step = if rows == 2 { 81 + extra } else { 104 + extra };
        let height = step * rows as i32;
        let width = (layout.width + 38).min(w - 30);
        let x = (w - width) / 2;
        let top = if pins && rows == 2 {
            (294 - height / 2).max(205)
        } else {
            324 - height / 2
        };
        let paper = if pins { 0xf5e1bf } else { 0xfff5dd };
        let tray_height = height + if rows == 2 { 128 } else { 92 };
        let frame = if pins {
            Box2(x - 3, top - 114, width + 6, tray_height + 84)
        } else {
            Box2(x, top - 100, width, height + 156)
        };
        self.area(frame, Op::Desk(Action::Interior));
        if arriving {
            let Box2(left, y, a, b) = s.desk_area(Piece::Pins);
            let ease = 1. - (1. - elapsed / ARRIVAL).powi(2);
            let to = |from: i32, dest: i32| from + (f64::from(dest - from) * ease).round() as i32;
            let tin = Box2(
                to(left, x - 3),
                to(y, top - 30),
                to(a, width + 6),
                to(b - 27, tray_height),
            );
            sprite(&self.c, Art::Tray, tin, 0, 10);
            sprite(
                &self.c,
                Art::Cover,
                Box2(tin.0, tin.1, tin.2, tin.3 * 3 / 4),
                0,
                3,
            );
        } else if pins {
            let tray = Box2(x - 3, top - 30, width + 6, tray_height);
            sprite(&self.c, Art::Tray, tray, 0, 11);
            if t >= 0.5 {
                let edge = (90. * (t * std::f64::consts::PI).cos()).round() as i32;
                sprite(
                    &self.c,
                    Art::Lid,
                    Box2(x, top - 23 + edge, width, 8 - edge),
                    0,
                    4,
                );
            }
        } else {
            // Only expose the bound edges of the cards behind the first.
            // The three tabs follow the order inside the wooden file box.
            let lip = top - 74 + (height + 128) * 145 / 1000;
            let tab = (width / 10).clamp(67, 102);
            for n in (1..=3).rev() {
                let progress = (1.35 * t - f64::from(3 - n) * 0.175).clamp(0., 1.);
                let extension = 1. - (1. - progress).powi(2);
                let y = lip - (extension * f64::from(8 * n)).round() as i32;
                let shift = 5 * n;
                let edge = Box2(x + shift, y, width - shift * 2, 60);
                let tx = x + width * 14 / 100 + (tab + 9) * (n - 1);
                let ty = y + 5 - (extension * 29.).round() as i32;
                let tint = [Finish::Mint, Finish::Amber, Finish::Ivory][(n - 1) as usize];
                self.c
                    .overlay(Box2(edge.0 + 1, y + 2, edge.2 + 3, 61), 0x583319, 12, 0.23);
                self.c.keycap(Box2(tx, ty, tab, 42), tint, 10);
                self.c.plate(edge, 0xffefcf, 0xc6a576, 10);
                self.c
                    .surface(Box2(edge.0 + 6, y + 1, edge.2 - 12, 2), 0xfffcf2, 1);
            }
            sprite(
                &self.c,
                Art::Index,
                Box2(x, top - 74, width, height + 128),
                0,
                5,
            );
        }
        let y = if pins { top - 88 } else { top - 37 };
        let mut title = name.to_owned();
        if s.feedback.active == Some(group) {
            let mask = s.number_masks()[group];
            title = format!("{name}   ·   {}", prefs::key(mask, 0).label());
        }
        // Until the lid has crossed the hinge the title would otherwise
        // float on the wood. The final hit targets are live immediately.
        let turned = !pins || t >= 0.78;
        if turned {
            self.text(
                Box2(x + 44, y, width - 330, 37),
                &title,
                18,
                0x254239,
                true,
                false,
            );
        }
        let link = Box2(x + width - 240, y, 124, 36);
        if s.has_more(layout, pins) {
            let op = Op::Browse(if end == start { Page::All } else { page });
            if turned {
                self.home_link(
                    link,
                    if end == start {
                        "全部应用"
                    } else {
                        "查看全部"
                    },
                    op,
                );
            } else {
                self.area(link, op);
            }
        }
        let close = Box2(x + width - 106, y, 70, 35);
        if turned {
            self.button(close, "收起", Op::Desk(Action::Close));
        } else {
            self.area(close, Op::Desk(Action::Close));
        }
        if end == start {
            let area = Box2(x + 46, top + 10, width - 92, height - 8);
            if self.area(area, Op::Browse(Page::All)) {
                self.c.overlay(area, self.p.hover, 10, 0.6)
            }
            if !arriving {
                self.center(
                    area,
                    if pins {
                        "还没有固定项，右键应用、网页或工具即可固定"
                    } else {
                        "浏览全部应用与工具  ›"
                    },
                    16,
                    self.p.soft,
                );
            }
        }
        let col = |i: usize| x + 38 + (width - 76) * i as i32 / layout.cols as i32;
        for (offset, i) in (start..end).enumerate() {
            let j = offset % layout.cols;
            let mut r = Box2(
                col(j) + 3,
                top + if pins { 4 } else { 18 } + (offset / layout.cols) as i32 * step,
                col(j + 1) - col(j) - 6,
                step - 6,
            );
            let target = r;
            if arriving {
                self.area(target, Op::Row(i));
                continue;
            }
            if !pins {
                let progress =
                    ((t * 1.45) - (offset as f64 / layout.cols as f64) * 0.45).clamp(0., 1.);
                r.1 += ((1. - progress).powi(2) * 27.) as i32;
                self.c
                    .plate(Box2(r.0, r.1 + 2, r.2, r.3), 0xc6af8c, 0xc6af8c, 8);
                self.c.plate(r, paper, 0xe6c89c, 8);
                self.c.surface(
                    Box2(r.0 + 8, r.1, r.2 / 3, 4),
                    [0xe38462, 0x599d94, 0xe3ac46][j % 3],
                    2,
                );
            }
            self.quick_item(i, group, target, r, paper, self.p.accent);
        }
        if pins && !arriving && t < 0.5 {
            let cover =
                ((t * std::f64::consts::PI).cos() * f64::from(tray_height * 3 / 4)).round() as i32;
            sprite(
                &self.c,
                Art::Cover,
                Box2(x - 3, top - 30, width + 6, cover.max(7)),
                0,
                3,
            );
            for pivot in [x + width / 4, x + 3 * width / 4] {
                self.c.keycap(
                    Box2(pivot - width / 26, top - 27, width / 13, 7),
                    Finish::Brass,
                    3,
                );
            }
        }
    }
    pub(in super::super) fn desk_sample(&self, target: Box2) {
        use desk::art::miniature as sprite;
        if !self.c.visible(target) {
            return;
        }
        wood(&self.c, target, Some(self.state.board()), &[], false);
        let w = target.2;
        let h = target.3;
        let width = desk::width(self.state.layout());
        let scaled = |r: Box2| {
            Box2(
                target.0 + r.0 * w / width,
                target.1 + r.1 * h / desk::HEIGHT,
                r.2 * w / width,
                r.3 * h / desk::HEIGHT,
            )
        };
        sprite(
            &self.c,
            Art::Paper,
            scaled(Box2(52, 12, width - 180, 70)),
            0,
            1,
        );
        sprite(&self.c, Art::Pencil, scaled(Box2(11, 46, 84, 20)), -58, 1);
        sprite(
            &self.c,
            Art::Seal,
            scaled(Box2(width - 109, 7, 78, 78)),
            6,
            1,
        );
        for (id, pos) in &self.state.board().0 {
            if !id.visible(&self.state.cfg) {
                continue;
            }
            let art = match id {
                Piece::Pins => Art::Tin,
                Piece::Recent => Art::Cards,
                Piece::Calendar => Art::Calendar,
                Piece::Cup => Art::Cup,
                Piece::Toolkit => Art::Box,
                Piece::Album => Art::Album,
                Piece::Summary => Art::Paper,
                _ if id.slot().is_some() => {
                    feature(self.state, id.slot().unwrap()).map_or(Art::Tool(0), |f| f.0)
                }
                _ => Art::collection(id.decoration().unwrap()),
            };
            let mut area = pos.area(*id, width);
            if id.decoration().is_none() && !matches!(id, Piece::Summary | Piece::Cup) {
                area.3 -= 27;
            }
            sprite(&self.c, art, scaled(area), pos.turn, 1);
        }
    }
}
