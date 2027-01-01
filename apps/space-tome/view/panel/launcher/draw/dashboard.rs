use super::*;
use chrono::Timelike;
use windows_sys::Win32::Graphics::GdiPlus as gp;

fn bytes(n: Option<u64>) -> String {
    let Some(n) = n else { return "—".into() };
    let mut v = n as f64;
    let mut unit = "B";
    for suffix in ["KB", "MB", "GB", "TB", "PB"] {
        if v < 1024. {
            break;
        }
        v /= 1024.;
        unit = suffix;
    }
    if v < 10. && v.fract() > 0.05 {
        format!("{v:.1} {unit}")
    } else {
        format!("{} {unit}", space_core::grouped(format_args!("{v:.0}")))
    }
}
fn elapsed(ms: Option<u64>) -> String {
    ms.map_or_else(
        || "—".into(),
        |n| format!("{}:{:02}", n / 3600000, (n / 60000) % 60),
    )
}

impl Painter<'_> {
    pub(super) fn totals<T>(&self, read: impl FnOnce(&Totals) -> Option<T>) -> Option<T> {
        TOTALS.with(|cell| {
            cell.borrow()
                .as_ref()
                .filter(|t| t.day == self.state.stats.day)
                .and_then(read)
        })
    }
    fn entry(&mut self, area: Box2, op: Op) -> bool {
        self.hits.push(Hit {
            area,
            op,
            dashboard_entry: true,
            icon: false,
        });
        self.state.dashboard_key.or(self.state.hover) == Some(op)
    }
    pub(super) fn dashboard(&mut self, tab: Tab) {
        let p = self.p;
        let white = self.p.art == space_theme::Art::Plain;
        if white {
            self.c.surface(Box2(26, 129, 776, 1), p.line, 0);
        }
        for (i, (page, title, icon)) in [
            (Tab::Today, "概览", "today"),
            (Tab::Monitor, "机况", "monitor"),
            (Tab::Tools, "工具", "grid"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 16 + i as i32 * 106;
            let active = page == tab;
            let rect = Box2(x, 86, 99, 36);
            let hot = self.area(rect, Op::Tab(page));
            if p.tactile() {
                let tint = if active {
                    Finish::Teal
                } else if hot {
                    Finish::Ivory
                } else {
                    [Finish::Amber, Finish::Mint, Finish::Ivory][i]
                };
                self.c.keycap(rect, tint, 7);
            } else if active && p.continuous() {
                self.c.tab_edge(p, rect)
            } else if active || hot {
                self.c.surface(
                    rect,
                    if active {
                        p.strong
                    } else if p.continuous() {
                        p.hover
                    } else {
                        p.bar
                    },
                    11,
                );
            }
            let color = if active {
                if p.continuous() {
                    p.ink
                } else {
                    p.on_accent()
                }
            } else if hot {
                p.strong
            } else {
                p.soft
            };
            glyph(&self.c, Box2(x + 16, 95, 18, 18), icon, color);
            self.text(Box2(x + 43, 86, 48, 36), title, 16, color, active, false);
        }
        self.back_to_home();
        if p.tactile() {
            self.c
                .plate(Box2(14, 133, 800, 441), 0xfff9e9, 0xe0c9a3, 10);
            self.c.overlay(Box2(18, 133, 792, 11), 0x986437, 5, 0.06);
        } else if p.continuous() {
            self.c.surface(Box2(26, 132, 776, 1), p.line, 0);
            if tab == Tab::Today {
                self.c.surface(Box2(26, 472, 776, 1), p.line, 0);
            }
        } else if tab == Tab::Today {
            self.c.surface(Box2(0, 132, 828, 341), p.paper, 0);
            self.c.surface(Box2(0, 132, 828, 1), p.line, 0);
            self.c.surface(Box2(0, 472, 828, 1), p.line, 0);
        } else {
            self.c.plate(
                Box2(13, 133, 802, 441),
                p.settings,
                if white || p.dark { p.line } else { 0xffffff },
                16,
            );
        }
        match tab {
            Tab::Today => self.overview(),
            Tab::Monitor => self.monitor(),
            Tab::Tools => self.tools(),
        }
        self.footer(583);
        if p.tactile() {
            self.turn_page();
            for x in [374, 406, 438, 556, 588, 620] {
                self.c.plate(Box2(x - 2, 134, 10, 9), 0x70442b, 0xfff2d5, 4);
                self.c.keycap(Box2(x, 112, 7, 27), Finish::Brass, 3);
            }
        }
    }
    pub(super) fn summary(&mut self, footer: Box2) {
        let s = self.state;
        let p = self.p;
        let metrics = &s.cfg.summary;
        let net = s.stats.monitor.as_deref();
        let n = metrics.len() as i32;
        let available = if s.on_desk() { footer.2 } else { footer.2 - 90 };
        let label = (self.style.secondary * 2 + 8).max(40);
        let room = label + 110;
        let prefix = if (available - label - 12) / n >= room {
            label + 12
        } else {
            0
        };
        let step = if s.on_desk() {
            (available - prefix) / n
        } else {
            ((available - prefix) / n).min(235)
        };
        let y = footer.1 + footer.3 / 2;
        let with_icons = step >= room;
        let stacked = step < label + 92;
        if prefix > 0 {
            self.label(
                Box2(footer.0 + 6, y - 17, label, 34),
                if metrics.iter().any(Metric::live) {
                    "摘要"
                } else {
                    "今日"
                },
                14,
                p.soft,
            );
        }
        for (i, &m) in metrics.iter().enumerate() {
            let (name, kind) = m.label();
            let value = match m {
                Metric::Typed => number(self.totals(|t| t.chars)),
                Metric::Keys => number(self.totals(|t| t.today_keys)),
                Metric::Clicks => number(self.totals(|t| t.clicks[0])),
                Metric::Writing => number(self.totals(|t| t.writing[0])),
                Metric::Traffic => bytes(net.and_then(|m| m.down?.checked_add(m.up?))),
                Metric::Download => bytes(net.and_then(|m| m.down)),
                Metric::Upload => bytes(net.and_then(|m| m.up)),
                Metric::Online => elapsed(net.and_then(|m| m.online)),
                Metric::Cpu => s.stats.reading(2).into(),
                Metric::Memory => s.stats.reading(3).into(),
                Metric::UpRate => s.stats.reading(0).into(),
                Metric::DownRate => s.stats.reading(1).into(),
            };
            let x = footer.0 + prefix + i as i32 * step;
            if i > 0 {
                self.c.surface(Box2(x - 1, y - 9, 1, 18), p.rim, 0);
            }
            let r = Box2(x + 2, footer.1 + 3, step - 5, footer.3 - 6);
            if self.area(r, Op::Summary(i)) {
                self.c.surface(r, p.hover, 8)
            }
            if with_icons {
                glyph(&self.c, Box2(x + 8, y - 9, 18, 18), kind, p.strong);
            }
            let pending = self
                .totals(|t| {
                    Some(match m {
                        Metric::Keys | Metric::Clicks => t.read_failed || t.input_pending(),
                        Metric::Typed => t.read_failed || t.wind_pending,
                        Metric::Writing => t.read_failed,
                        _ => false,
                    })
                })
                .unwrap_or(false);
            let ink = if pending { p.warning(0xa76026) } else { p.soft };
            let cell = if stacked {
                self.center(
                    Box2(x + 2, footer.1 + 2, step - 4, footer.3 / 2 - 3),
                    name,
                    12,
                    ink,
                );
                Box2(x + 2, y - 1, step - 4, footer.3 / 2)
            } else {
                let left = if with_icons { 31 } else { 7 };
                self.label(Box2(x + left, y - 17, label, 34), name, 14, ink);
                Box2(x + left + label, y - 17, step - left - label - 6, 34)
            };
            super::super::super::preferences::ink(
                &self.c,
                cell,
                &value,
                self.style.numbers,
                p.ink,
                if stacked { DT_CENTER } else { DT_LEFT },
                true,
                &self.style.digits,
            );
        }
    }
    fn overview(&mut self) {
        let s = self.state;
        let p = self.p;
        let row = usize::from(s.cumulative);
        let focus = match s.hover {
            Some(Op::Figure(i)) if i < 2 => Some(i),
            _ => None,
        };
        self.area(print::PLOT, Op::Plot);
        let (mut rows, extra, reading) = TOTALS.with(|cell| {
            let data = cell.borrow();
            let today = Local::now().date_naive().to_string();
            let valid = data.as_ref().filter(|v| v.day == today || row == 1);
            let mut extra = data
                .as_ref()
                .map_or([[None; 2]; 2], |v| [v.clicks, v.writing]);
            if !data.as_ref().is_some_and(|v| v.day == today) {
                for a in &mut extra {
                    a[0] = None
                }
            }
            (
                row_values(data.as_ref(), &today),
                extra,
                print::draw(
                    &self.c,
                    row,
                    focus,
                    s.hour,
                    valid,
                    p,
                    (HEADER_BOTTOM, s.dimensions.1),
                ),
            )
        });
        let mut titles = ["今日", "累计"];
        if let Some(r) = reading {
            if s.cumulative {
                rows[0] = r.values[0];
                titles[0] = "该时段";
            } else {
                rows = r.values;
                titles = ["该时段", "均值"];
            }
        }
        for (i, title) in titles.into_iter().enumerate() {
            let active = if s.hour.is_some() { i == 0 } else { i == row };
            let r = Box2(25, 384 + i as i32 * 40, 76, 33);
            let hot = self.area(r, Op::Period(i == 1));
            if p.tactile() {
                self.c.keycap(
                    r,
                    if active {
                        Finish::Teal
                    } else if hot {
                        Finish::Mint
                    } else {
                        Finish::Ivory
                    },
                    5,
                );
            } else if hot || active {
                self.c
                    .surface(r, if active { p.strong } else { p.hover }, 11)
            }
            self.text(
                r,
                title,
                14,
                if active { p.on_accent() } else { p.soft },
                active,
                true,
            );
        }
        for (i, title) in ["打字数", "按键数", "鼠标点击", "写作字数"]
            .into_iter()
            .enumerate()
        {
            let x = 111 + i as i32 * 174;
            let ink = if i < 2 { print::series(p)[i] } else { p.ink };
            let cell = Box2(x, 347, 171, 116);
            let hot = self.area(cell, Op::Figure(i));
            if p.tactile() {
                self.c.plate(
                    Box2(x + 2, 350, 167, 113),
                    if hot { p.hover } else { 0xfffcf0 },
                    0xe4cdab,
                    5,
                );
                self.c.surface(
                    Box2(x + 10, 354, 151, 24),
                    art::blend(Finish::index(i), 0xfffced, 0.52),
                    4,
                );
                self.c.surface(Box2(x + 9, 419, 153, 1), p.line, 0);
            } else if hot {
                self.c.surface(cell, p.hover, 12)
            }
            if i < 2 {
                self.c.surface(Box2(x + 35, 363, 17, 4), ink, 2);
                self.text(Box2(x + 60, 347, 93, 35), title, 16, ink, true, false);
            } else {
                glyph(
                    &self.c,
                    Box2(x + 30, 355, 18, 18),
                    if i == 2 { "mouse" } else { "pen" },
                    p.soft,
                );
                self.text(Box2(x + 56, 347, 108, 35), title, 16, p.soft, false, false);
            }
            for k in 0..2 {
                let n = if i < 2 {
                    rows[k][i]
                } else if s.hour.is_some() && !(s.cumulative && k == 1) {
                    None
                } else {
                    extra[i - 2][k]
                };
                let active = if s.hour.is_some() { k == 0 } else { k == row };
                let size = if active {
                    self.style.numbers + 3
                } else {
                    (self.style.secondary + 1).min(self.style.numbers)
                };
                super::super::super::preferences::ink(
                    &self.c,
                    Box2(x, 382 + k as i32 * 40, 171, 36),
                    &number(n),
                    size,
                    if active { ink } else { p.soft },
                    DT_CENTER,
                    active || self.style.bold,
                    &self.style.digits,
                );
            }
            if i < 3 {
                self.c.surface(Box2(x + 172, 371, 1, 72), p.line, 0);
            }
        }
        let tools = Box2(14, 486, 800, 80);
        if p.tactile() {
            self.c.finish(tools, Finish::Maple, 12);
            self.c.finish(Box2(21, 492, 786, 66), Finish::Inset, 10);
        } else if !p.continuous() {
            self.c.plate(tools, p.card, p.line, 15);
        }
        for (i, id) in s.cfg.featured.iter().enumerate() {
            let x = 33 + 191 * i as i32;
            if i != 0 {
                self.c.surface(Box2(x, 504, 1, 38), p.line, 0)
            }
            if let Some(item) = s.index.lookup.get(id) {
                let Source::Tool(action) = item.source else {
                    continue;
                };
                let r = Box2(x + 6, 489, 179, 69);
                let hot = self.entry(r, Op::Command(action));
                let bg = if hot { p.hover } else { p.card };
                if hot {
                    self.c.surface(r, bg, 12)
                }
                if p.tactile() {
                    let turn = s
                        .board()
                        .0
                        .iter()
                        .find(|(piece, _)| piece.slot() == Some(i))
                        .map_or(0, |(_, pose)| pose.turn);
                    desk::art::miniature(
                        &self.c,
                        desk::art::Art::tool(&item.id),
                        Box2(x + 13, 500, 48, 46),
                        turn,
                        3,
                    );
                } else {
                    self.icon(item, Box2(x + 23, 506, 35, 35), bg);
                }
                self.text(
                    Box2(x + 69, 492, 110, 63),
                    if p.tactile() {
                        table::tool_label(item)
                    } else if action == frame::HELP_ACTION {
                        "操作表"
                    } else {
                        &item.name
                    },
                    17,
                    p.ink,
                    false,
                    false,
                );
            }
        }
    }
    fn monitor(&mut self) {
        let s = self.state;
        let p = self.p;
        let stats = &s.stats;
        let net = stats.monitor.as_deref();
        let status = if stats.live_error {
            "机况连接已断开"
        } else if stats.net_error {
            "流量统计暂不可用"
        } else if net.is_some_and(|n| !n.enabled) {
            "机况记录已关闭"
        } else if stats.live.is_none() {
            "正在读取机况…"
        } else {
            "实时机况"
        };
        self.text(Box2(27, 142, 291, 38), status, 18, p.ink, true, false);
        let active = stats
            .live
            .as_ref()
            .and_then(|v| v.link.as_ref())
            .map_or("", |link| link.alias.as_str());
        if !active.is_empty() {
            self.button(Box2(571, 142, 136, 37), active, Op::MonitorSettings(2));
        }
        self.button(
            Box2(707, 142, 98, 37),
            "机况设置  ›",
            Op::MonitorSettings(0),
        );
        if p.tactile() {
            self.c.finish(Box2(25, 188, 778, 101), Finish::Inset, 10);
            self.c.plate(Box2(30, 193, 768, 91), 0xe5ebcc, 0xa29f78, 7);
        } else if p.continuous() {
            self.c.surface(Box2(26, 289, 776, 1), p.line, 0);
        } else {
            self.c.plate(Box2(25, 188, 778, 101), p.card, p.line, 14);
        }
        let mut readings = vec![(2, "CPU"), (3, "内存")];
        for (i, title) in [
            (4, "GPU"),
            (5, "CPU 温度"),
            (6, "GPU 温度"),
            (7, "硬盘温度"),
        ] {
            if stats.reading(i) != "—" {
                readings.push((i, title))
            }
        }
        readings.extend([(1, "下行"), (0, "上行")]);
        // The network popup and hourly series use download first. Live
        // readings arrive in the reverse order.
        let [down, up] = p.series();
        let step = 776 / readings.len() as i32;
        for (i, (index, label)) in readings.into_iter().enumerate() {
            let x = 26 + i as i32 * step;
            if i != 0 {
                self.c.surface(Box2(x, 209, 1, 57), p.line, 0)
            }
            self.center(Box2(x + 4, 201, step - 8, 27), label, 14, p.soft);
            self.text(
                Box2(x + 5, 230, step - 10, 39),
                stats.reading(index),
                20,
                match index {
                    1 => down,
                    0 => up,
                    _ => p.strong,
                },
                true,
                true,
            );
        }
        for (i, (name, value)) in [
            ("今日下载", bytes(net.and_then(|m| m.down))),
            ("今日上传", bytes(net.and_then(|m| m.up))),
            ("在线时长", elapsed(net.and_then(|m| m.online))),
            ("采样时长", elapsed(net.and_then(|m| m.sampled))),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 29 + i as i32 * 195;
            let color = p.series().get(i).copied().unwrap_or(p.ink);
            // Move the value below the label when a single line would
            // shrink either role. The plot retains its original hit area.
            if self.style.secondary * 4 + self.style.body * 4 > 166 {
                if i < 2 {
                    self.c.surface(Box2(x + 18, 310, 14, 4), color, 2);
                }
                self.text(Box2(x + 36, 295, 120, 32), name, 14, p.soft, false, true);
                self.text(Box2(x + 6, 327, 179, 36), &value, 16, color, true, true);
            } else {
                if i < 2 {
                    self.c.surface(Box2(x, 325, 14, 4), color, 2)
                }
                self.label(Box2(x + 20, 308, 75, 38), name, 14, p.soft);
                self.text(Box2(x + 103, 308, 85, 38), &value, 16, color, true, false);
            }
        }
        let r = Box2(50, 367, 726, 103);
        self.area(r, Op::Plot);
        self.curve(r);
        for (i, (name, op)) in [
            ("应用网络", Op::Command(view::APP_NETWORK)),
            ("流量历史", Op::Command(view::APP_HISTORY)),
            ("机况统计", Op::Command(view::MONITOR)),
            ("任务栏排版", Op::MonitorSettings(1)),
            ("流量提醒", Op::MonitorSettings(3)),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Box2(26 + i as i32 * 157, 526, 147, 39);
            let hot = self.entry(r, op);
            if p.tactile() {
                self.c
                    .keycap(r, if hot { Finish::Mint } else { Finish::Ivory }, 9);
            } else if !p.continuous() || hot {
                self.c.surface(r, if hot { p.hover } else { p.card }, 10);
            }
            self.center(r, name, 14, p.accent);
        }
    }
    fn tools(&mut self) {
        let s = self.state;
        let count = s.index.tools.len().div_ceil(15);
        self.text(
            Box2(26, 141, 260, 40),
            "SpaceTome 工具",
            18,
            self.p.ink,
            true,
            false,
        );
        for (i, label) in ["常用功能", "设置与管理", "更多工具"]
            .into_iter()
            .enumerate()
            .take(count)
        {
            let r = Box2(306 + i as i32 * 111, 146, 107, 34);
            if s.tool_page == i && !self.p.continuous() {
                self.c.surface(r, self.p.selected, 9);
            }
            self.button(r, label, Op::ToolPage(i));
            if s.tool_page == i {
                self.c.tab_edge(self.p, r);
            }
        }
        self.button(
            Box2(689, 146, 114, 34),
            "全部应用  ›",
            Op::Browse(Page::All),
        );
        for (i, item) in s
            .index
            .tools
            .iter()
            .skip(s.tool_page * 15)
            .take(15)
            .enumerate()
        {
            let x = 27 + (i % 5) as i32 * 156;
            let y = 198 + (i / 5) as i32 * 103;
            self.tile(item, Box2(x, y, 151, 96));
        }
        self.c.surface(Box2(26, 515, 776, 1), self.p.line, 0);
        self.label(
            Box2(26, 531, 505, 36),
            "右键工具可以固定到主面板，或设置搜索别名。",
            14,
            self.p.soft,
        );
        self.button(
            Box2(554, 531, 120, 36),
            "常用工具  ›",
            Op::Section(Section::Dashboard),
        );
        self.button(
            Box2(679, 531, 120, 36),
            "管理固定项  ›",
            Op::Browse(Page::Pins),
        );
    }
    fn tile(&mut self, item: &Item, r: Box2) {
        let Source::Tool(id) = item.source else {
            return;
        };
        let hot = self.entry(r, Op::Command(id));
        let bg = if hot { self.p.hover } else { self.p.card };
        if self.p.tactile() {
            self.c
                .finish(r, if hot { Finish::Mint } else { Finish::Inset }, 10);
            self.c
                .surface(Box2(r.0 + 3, r.1 + 4, r.2 - 6, r.3 - 8), bg, 7);
        } else if hot || !self.p.continuous() {
            self.group(
                Box2(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2),
                hot,
                if hot { self.p.rim } else { self.p.line },
                12,
            );
        }
        let key = catalog::shortcut(id);
        let offset = if key.is_some() { 0 } else { 11 };
        if self.p.tactile() {
            let size = if hot { 43 } else { 39 };
            desk::art::sprite(
                &self.c,
                desk::art::Art::tool(&item.id),
                Box2(r.0 + (r.2 - size) / 2, r.1 + 5 + offset, size, size),
                -4,
                if hot { 4 } else { 2 },
            );
        } else {
            self.icon(
                item,
                Box2(r.0 + (r.2 - 30) / 2, r.1 + 10 + offset, 30, 30),
                bg,
            );
        }
        self.center(
            Box2(r.0 + 2, r.1 + 41 + offset, r.2 - 4, 28),
            if self.p.tactile() {
                table::tool_label(item)
            } else {
                &item.name
            },
            15,
            self.p.ink,
        );
        if let Some(key) = key {
            let cap = Box2(r.0 + (r.2 - 84) / 2, r.1 + 69, 84, 20);
            if self.p.tactile() {
                self.c.keycap(cap, Finish::Ivory, 6);
            } else {
                self.c.surface(cap, self.p.even, 6);
            }
            self.center(cap, &key, 12, self.p.soft);
        }
    }
    fn footer(&mut self, y: i32) {
        let p = self.p;
        self.c.surface(Box2(26, y, 776, 1), p.line, 0);
        let paused = disabled();
        let warning = TOTALS.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|t| t.warning(&self.state.stats.day))
        });
        let (title, color) = if paused && crate::space_input::paused() {
            ("键控和键迹已暂停", p.warning(0xac6925))
        } else if paused {
            ("键控已暂停", p.warning(0xac6925))
        } else if crate::space_input::paused() {
            ("键迹已暂停", p.warning(0xac6925))
        } else if let Some(warning) = warning {
            (warning, p.warning(0xa76026))
        } else {
            (
                if self.style.secondary > 19 {
                    "运行中"
                } else {
                    "SpaceTome 运行中"
                },
                p.accent,
            )
        };
        if self.area(Box2(20, y + 10, 159, 36), Op::Command(catalog::RUN_STATE)) {
            self.c.surface(Box2(20, y + 10, 159, 36), p.hover, 8);
        }
        self.c.surface(Box2(26, y + 25, 7, 7), color, 4);
        if let Some(note) = warning.filter(|_| paused || crate::space_input::paused()) {
            self.label(Box2(42, y + 8, 142, 19), title, 13, p.soft);
            self.label(Box2(42, y + 27, 142, 19), note, 13, color);
        } else {
            self.label(Box2(42, y + 10, 142, 36), title, 14, p.soft);
        }
        let r = Box2(178, y + 10, 36, 36);
        if self.area(r, Op::Refresh) {
            self.c.surface(r, p.hover, 7);
        }
        glyph(&self.c, Box2(188, y + 20, 16, 16), "refresh", p.soft);
        if !paused {
            for (i, (id, name, on)) in mode_commands().into_iter().enumerate() {
                if i == 1 && !crate::view::MODEL.with(|m| m.borrow().modes.split) {
                    continue;
                }
                let x = if i == 0 { 219 } else { 373 };
                let r = Box2(x, y + 10, if i == 0 { 148 } else { 195 }, 36);
                let hot = self.area(r, Op::Command(id));
                if hot {
                    self.c.surface(r, p.hover, 8)
                }
                self.label(Box2(x + 9, y + 10, r.2 - 55, 36), name, 14, p.soft);
                let x = x + r.2 - 38;
                if p.tactile() {
                    self.c
                        .finish(Box2(x - 3, y + 18, 35, 21), Finish::Inset, 10);
                    self.c.surface(
                        Box2(x - 1, y + 20, 31, 17),
                        if on { p.strong } else { p.rim },
                        8,
                    );
                    self.c.keycap(
                        Box2(x + if on { 14 } else { -1 }, y + 20, 16, 16),
                        Finish::Ivory,
                        8,
                    );
                    continue;
                }
                self.c.surface(
                    Box2(x, y + 20, 30, 16),
                    if on {
                        p.accent
                    } else {
                        art::blend(p.soft, p.bar, 0.46)
                    },
                    8,
                );
                self.c.surface(
                    Box2(x + if on { 16 } else { 2 }, y + 22, 12, 12),
                    if on { p.on_accent() } else { 0xffffff },
                    6,
                );
            }
        }
        for (x, w, id, kind, title) in [
            (574, 78, catalog::MIXER, "mix", "混音"),
            (
                657,
                111,
                view::PAUSE,
                if paused { "resume" } else { "pause" },
                if paused {
                    "恢复键控"
                } else {
                    "暂停键控"
                },
            ),
        ] {
            let r = Box2(x, y + 10, w, 36);
            if self.area(r, Op::Command(id)) {
                self.c.surface(r, p.hover, 9);
            }
            glyph(&self.c, Box2(x + 8, y + 19, 18, 18), kind, p.strong);
            self.label(Box2(x + 31, y + 10, w - 34, 36), title, 14, p.strong);
        }
        self.icon_button(
            Box2(770, y + 10, 40, 36),
            Op::Command(frame::TRAY_MENU),
            "more",
            21,
        );
    }
}

type Lines = [Option<[f64; 24]>; 2];
impl Painter<'_> {
    fn curve(&mut self, r: Box2) {
        if !self.c.visible(Box2(0, 303, 828, 211)) {
            return;
        }
        let s = self.state;
        let data = s.stats.monitor.as_ref().map_or([None; 2], |m| m.hours);
        let values = data.map(|a| a.map(|a| a.map(|n| n as f64)));
        let max = values
            .iter()
            .flatten()
            .flatten()
            .copied()
            .fold(1., f64::max);
        let n = Local::now().hour() as usize + 1;
        let p = self.p;
        if p.tactile() {
            self.c.graph_paper(r);
        }
        self.c.surface(Box2(r.0, r.1 + r.3, r.2, 1), p.line, 0);
        for i in 0..=6 {
            let x = r.0 + (r.2 * i) / 6;
            for j in (0..r.3).step_by(7) {
                self.c.surface(Box2(x, r.1 + j, 1, 3), p.line, 0);
            }
            self.center(
                Box2(x - 24, r.1 + r.3 + 6, 48, 25),
                &format!("{:02}:00", i * 4),
                12,
                p.soft,
            );
        }
        if data.iter().all(Option::is_none) {
            let error = s.stats.net_error;
            self.center(
                r,
                if error {
                    "暂时无法读取，点击下方刷新"
                } else {
                    "暂无分时数据"
                },
                14,
                p.soft,
            );
            return;
        }
        self.draw_lines(r, &values, max, n);
        if let Some(i) = s.hour.filter(|&i| i < n) {
            let x = r.0 + ((2 * i + 1) as i32 * r.2) / 48;
            self.c.surface(Box2(x, r.1, 1, r.3), p.soft, 0);
            let left = (x - 132).clamp(r.0, r.0 + r.2 - 264);
            let value = |j: usize| {
                let v = data[j].map(|a| a[i]);
                bytes(v)
            };
            self.c.surface(Box2(left, r.1 - 15, 264, 30), p.strong, 8);
            self.center(
                Box2(left, r.1 - 15, 264, 30),
                &format!("{i:02} 时    下载 {}    上传 {}", value(0), value(1)),
                13,
                p.on_accent(),
            );
        }
    }
    fn draw_lines(&self, r: Box2, data: &Lines, max: f64, n: usize) {
        unsafe {
            let Some(g) = self.c.graphics() else {
                return;
            };
            let scale = self.c.s as f32;
            let draw = |values: &[f64], amp: f64, width: f32, ink: u32| {
                let mut points = [gp::PointF { X: 0., Y: 0. }; 24];
                for (i, &v) in values.iter().enumerate() {
                    let x = r.0 as f64 + r.2 as f64 * (i as f64 + 0.5) / 24.;
                    let y = f64::from(r.1 + r.3) - (v / max) * f64::from(r.3 - 8) * amp;
                    points[i] = gp::PointF {
                        X: x as f32 * scale,
                        Y: y as f32 * scale,
                    };
                }
                gp::GdipSetPenWidth(g.pen(), width * scale);
                gp::GdipSetPenColor(g.pen(), ink);
                if values.len() == 1 {
                    gp::GdipDrawEllipse(
                        g.graphics(),
                        g.pen(),
                        points[0].X,
                        points[0].Y,
                        scale,
                        scale,
                    );
                } else {
                    gp::GdipDrawCurve2(
                        g.graphics(),
                        g.pen(),
                        points.as_ptr(),
                        values.len() as i32,
                        0.33,
                    );
                }
            };
            let mut saved = 0;
            if gp::GdipSaveGraphics(g.graphics(), &mut saved) != gp::Ok {
                return;
            }
            gp::GdipSetClipRect(
                g.graphics(),
                r.0 as f32 * scale,
                r.1 as f32 * scale,
                r.2 as f32 * scale,
                (r.3 + 1) as f32 * scale,
                gp::CombineModeIntersect,
            );
            for (i, color) in self.p.series().into_iter().enumerate() {
                if let Some(v) = &data[i] {
                    if self.p.art == space_theme::Art::Hills {
                        for line in 2..13 {
                            draw(&v[..n], line as f64 / 13., 0.75, 0x40000000 | color);
                        }
                    }
                    if self.p.dark {
                        draw(&v[..n], 1., 6., 0x17000000 | color);
                        draw(&v[..n], 1., 3.5, 0x22000000 | color);
                    }
                    draw(&v[..n], 1., 1.85, 0xff000000 | color);
                }
            }
            gp::GdipRestoreGraphics(g.graphics(), saved);
        }
    }
}
