//! Scheme sidebar and in-place naming.
use super::*;
impl<S: Surface> PageLayout<'_, S> {
    pub(super) fn tree(&mut self, u: &State, l: &Library, side: i32) {
        self.out
            .label(r(20, 51, 70, 64), "布局方案", 15, true, self.p.ink, false);
        self.button(
            r(side - 69, 68, 26, 30),
            "分组",
            Name(Naming::NewGroup),
            false,
        );
        self.button(
            r(side - 39, 68, 26, 30),
            "＋",
            Name(Naming::New(None)),
            false,
        );
        let mut rows = vec![];
        let mut top = 0;
        let mut reveal = None;
        for g in (0..l.groups.len()).map(Some).chain([None]) {
            let group = g.map(|j| &l.groups[j]);
            if let Some(j) = g {
                rows.push((top, Fold(j)));
                top += 34;
                if l.groups[j].folded {
                    top += 8;
                    continue;
                }
            } else if top != 0 {
                rows.push((top, Blank));
                top += 12;
            }
            for (i, _) in l
                .items
                .iter()
                .enumerate()
                .filter(|(_, p)| p.group == group.map_or("", |g| &g.name))
            {
                if u.index == i && self.reveal {
                    reveal = Some((top, 40))
                }
                rows.push((top, Plan(i)));
                top += 42;
            }
            if u.naming() == Some(Naming::New(g)) {
                rows.push((top, Name(Naming::New(g))));
                top += 42;
            }
            if g.is_some() {
                top += 21
            }
        }
        if u.naming() == Some(Naming::NewGroup) {
            rows.push((top, Name(Naming::NewGroup)));
            top += 42;
        }
        if u.naming().is_some() {
            reveal = rows
                .iter()
                .find(|(_, a)| match a {
                    Plan(j) => u.naming() == Some(Naming::Plan(*j)),
                    Fold(j) => u.naming() == Some(Naming::Group(*j)),
                    Name(_) => true,
                    _ => false,
                })
                .map(|(y, _)| (*y, 40))
        }
        let offset = self.begin(0, r(0, 122, side - 1, self.h - 177), top + 3, reveal);
        for (dy, a) in rows {
            let y = dy + offset;
            if y + 40 < 115 || y > self.h - 8 {
                continue;
            }
            let b = r(10, y + 1, side - 20, 39);
            let hot = b.contains(self.pt.0, self.pt.1) || self.focus == Some(a);
            if matches!(self.drag, Some(Plan(_))) && hot {
                self.out.fill(
                    r(
                        12,
                        y + if self.pt.1 < y + 20 { 0 } else { 38 },
                        side - 27,
                        2,
                    ),
                    self.p.strong,
                )
            }
            match a {
                Fold(j) => {
                    if j != 0 {
                        self.out.fill(r(12, y - 10, side - 24, 1), self.p.line);
                    }
                    if u.naming() == Some(Naming::Group(j)) {
                        self.input(r(14, y, side - 30, 32), INPUT, false);
                        continue;
                    }
                    let g = &l.groups[j];
                    self.hit(r(10, y, side - 22, 32), a);
                    self.out.symbol(
                        r(15, y + 9, 15, 15),
                        if g.folded { Glyph::Right } else { Glyph::Down },
                        self.p.soft,
                        (22, y + 15),
                    );
                    let x = if hot && side < 190 {
                        32
                    } else {
                        self.symbol(r(39, y + 7, 17, 17), Glyph::Group, self.p.soft);
                        62
                    };
                    self.out.label(
                        r(x, y, side - x - if hot { 73 } else { 44 }, 32),
                        &g.name,
                        13,
                        false,
                        self.p.soft,
                        false,
                    );
                    if hot || self.focus == Some(Menu(Tools::Group(j))) {
                        self.button(
                            r(side - 71, y, 27, 31),
                            "＋",
                            Name(Naming::New(Some(j))),
                            false,
                        );
                        self.button(r(side - 42, y, 29, 31), "…", Menu(Tools::Group(j)), false);
                    } else {
                        let count = l.items.iter().filter(|s| s.group == g.name).count();
                        self.out.label(
                            r(side - 40, y, 28, 32),
                            &count.to_string(),
                            12,
                            false,
                            self.p.soft,
                            true,
                        );
                    }
                }
                Plan(j) => {
                    if u.naming() == Some(Naming::Plan(j)) {
                        self.input(r(16, y + 2, side - 32, 33), INPUT, false);
                        continue;
                    }
                    let p = &l.items[j];
                    let enabled = p.enabled();
                    let show = hot || self.focus == Some(Menu(Tools::Plan(j)));
                    let selected = u.index == j;
                    if selected {
                        self.out.tile(b, self.p.selected, self.p.selected, 7);
                        self.out.fill(r(10, y + 10, 3, 21), self.p.strong)
                    } else if hot {
                        self.out.tile(b, self.p.hover, self.p.hover, 7)
                    }
                    self.hit(b, a);
                    let x = if p.group.is_empty() || side < 185 {
                        19
                    } else {
                        37
                    };
                    let hide_icon = enabled && show;
                    if !hide_icon {
                        self.miniature(x, y + 13, p);
                    }
                    let title = if hide_icon { x - 3 } else { x + 28 };
                    let edge = side - if show { 46 } else { 19 };
                    self.out.label(
                        r(title, y, edge - title - if enabled { 16 } else { 0 }, 40),
                        &p.name,
                        14,
                        selected,
                        if selected { self.p.strong } else { self.p.ink },
                        false,
                    );
                    if show {
                        self.button(
                            r(side - 43, y + 5, 29, 30),
                            "…",
                            Menu(Tools::Plan(j)),
                            false,
                        )
                    }
                    if enabled {
                        let color = if p.mixed() { 0xe4a855 } else { self.p.strong };
                        self.out.tile(r(edge - 10, y + 17, 6, 6), color, color, 3);
                    }
                }
                Name(_) => self.input(r(16, y + 3, side - 34, 32), INPUT, false),
                _ => self.out.fill(r(18, y + 1, side - 37, 1), self.p.line),
            }
        }
        self.end(0);
    }
}
