use super::*;
use space_monitor_core::config::{AppearanceStatus, BRUSHES, SCENES};
mod views;
fn item_area(slot: usize) -> Box2 {
    Box2(
        18 + (slot % 2) as i32 * 183,
        150 + 42 * (slot / 2) as i32,
        177,
        38,
    )
}
fn edit_area(a: Box2) -> Box2 {
    Box2(a.0 + 37, a.1 + 8, 111, 23)
}
#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    start: (i32, i32),
    moving: bool,
    target: Option<usize>,
}
fn reorder(order: &mut Vec<usize>, from: usize, to: usize) {
    let id = order.remove(from);
    order.insert(to, id);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Tab(usize),
    Appearance,
    Scene(usize),
    Brush(usize, u8),
    Refresh(usize),
    Item(usize),
    Remove(usize),
    Edit(Field),
    Confirm,
    Toggle(usize),
    History(usize),
    Unit,
    Test,
    ExportCsv,
    Choice(usize, usize),
    Adapter,
    AppNetwork,
    Bits,
}
impl Change {
    pub(super) fn keep_focus(self) -> bool {
        matches!(
            self,
            Self::Appearance
                | Self::Toggle(_)
                | Self::History(_)
                | Self::Unit
                | Self::AppNetwork
                | Self::Bits
                | Self::Choice(..)
        )
    }
}
#[derive(Default)]
pub(super) struct State {
    pub(super) tab: usize,
    refresh: Option<u64>,
    drag: Option<Drag>,
    saved: Option<Snapshot>,
    draft: Settings,
    unfinished: Vec<(Field, String)>,
}
impl State {
    pub(super) fn changed(&self) -> bool {
        !self.unfinished.is_empty()
            || self
                .saved
                .as_ref()
                .is_some_and(|s| s.settings != self.draft)
    }
    pub(super) fn new(tab: usize) -> Self {
        Self {
            tab,
            refresh: if cfg!(test) {
                Some(0)
            } else {
                network::interval()
            },
            ..Self::default()
        }
    }
    pub(super) fn title(&self) -> &'static str {
        if self.saved.is_none() {
            "机况设置"
        } else {
            [
                "显示项目",
                "任务栏排版",
                "网络设置",
                "机况提醒",
                "应用流量",
                "任务栏外观",
                "硬件采集",
            ][self.tab]
        }
    }
    pub(super) unsafe fn resume(&mut self, ui: &mut Ui, tab: usize) {
        if self.tab != tab || ui.sub != Sub::None {
            if matches!(ui.sub, Sub::Input(Field::Tag(_))) {
                self.confirm(ui);
            }
            self.park_field(ui);
            self.tab = tab;
            ui.sub = Sub::None;
            ui.focus = None;
            ui.offset = 0;
        }
    }
    pub(super) fn pointer(&mut self, ui: &mut Ui, msg: u32, x: i32, y: i32) -> bool {
        if msg == WM_LBUTTONDOWN {
            self.drag = None;
            if self.tab == 0 && ui.sub == Sub::None && ui.pending.is_none() {
                if let Some(from) = (0..self.draft.order.len()).find(|&slot| {
                    let area = item_area(slot);
                    area.hit(x, y) && x < area.0 + 153
                }) {
                    self.drag = Some(Drag {
                        from,
                        start: (x, y),
                        moving: false,
                        target: None,
                    });
                }
            }
            return false;
        }
        if !matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP) {
            return self.drag.take().is_some();
        }
        let Some(d) = &mut self.drag else {
            return false;
        };
        if (x - d.start.0).abs().max((y - d.start.1).abs()) >= 5 {
            d.moving = true;
        }
        d.target = (0..self.draft.order.len()).find(|&i| item_area(i).hit(x, y));
        if msg == WM_MOUSEMOVE {
            return d.moving;
        }
        let d = self.drag.take().unwrap();
        if d.moving {
            if let Some(to) = d.target {
                reorder(&mut self.draft.order, d.from, to);
            }
            ui.focus = None;
        }
        d.moving
    }
    pub(super) fn move_focused(&mut self, ui: &mut Ui, delta: i32) -> bool {
        let Some((Op::SpaceMonitor(Change::Edit(Field::Tag(id))), _)) =
            ui.focus.and_then(|i| ui.controls.get(i))
        else {
            return false;
        };
        let Some(from) = self.draft.order.iter().position(|i| i == id) else {
            return false;
        };
        let to = (from as i32 + delta).clamp(0, self.draft.order.len() as i32 - 1) as usize;
        reorder(&mut self.draft.order, from, to);
        ui.focus = ui.focus.map(|n| n + 2 * to - 2 * from);
        true
    }
    pub(super) fn watch_link(&self, ui: &Ui) -> bool {
        matches!(self.tab, 2 | 5) && ui.sub == Sub::None && self.saved.is_some()
    }
    pub(super) fn background_read(&self) -> Action {
        if self.tab == 5 {
            Action::Live
        } else {
            Action::Link
        }
    }
    pub(super) fn update_link(&mut self, result: Reply) -> bool {
        let Some(s) = &mut self.saved else {
            return false;
        };
        // Updating a hardware reading must never replace a pending edit
        // or its optimistic-concurrency token.
        if self.tab == 5 {
            if let Ok(snap) = result {
                let changed = s.appearance != snap.appearance;
                s.appearance = snap.appearance;
                return changed;
            }
            return false;
        }
        let was = s.link.take();
        if let Ok(snapshot) = result {
            if s.settings.adapter == snapshot.settings.adapter {
                s.link = snapshot.link;
            }
            s.adapters = snapshot.adapters;
        }
        s.link != was
    }
    pub(super) fn complete(&mut self, ui: &mut Ui, action: Action, result: Reply) -> bool {
        match result {
            Ok(snapshot) => match action {
                Action::Read => {
                    self.draft = snapshot.settings.clone();
                    self.saved = Some(snapshot);
                    ui.notice.clear()
                }
                Action::Save { .. } => return true,
                Action::TestAlert => ui.notice = "测试通知已发送".into(),
                Action::ExportCsv => ui.notice = "流量 CSV 已导出".into(),
                Action::Display(_)
                | Action::Network
                | Action::Link
                | Action::Live
                | Action::Dashboard => unreachable!(),
            },
            Err(err) => ui.notice = err,
        }
        false
    }
    #[cfg(test)]
    pub(super) fn fixture(&mut self) {
        let mut snap = Snapshot::default();
        snap.settings.appearance.enabled = true;
        snap.appearance = AppearanceStatus::Active(1);
        snap.values[0] = "1.42 MB/s".into();
        snap.settings.order.extend([13, 14, 15]);
        snap.values[13] = number(Some(28651));
        snap.values[14] = number(Some(8632));
        snap.values[15] = "SS126".into();
        snap.link = Some(space_monitor_core::config::Link {
            alias: "WLAN".into(),
            description: "Wi-Fi 6 Wireless Network Adapter".into(),
        });
        snap.settings.enabled = [true, true, true, false, false, false];
        self.draft = snap.settings.clone();
        self.saved = Some(snap);
    }
    pub(super) unsafe fn perform(&mut self, ui: &mut Ui, h: HWND, op: Op) -> bool {
        let mut leave = false;
        match op {
            Op::Back => {
                if let Sub::Input(_) = ui.sub {
                    self.close_input(ui)
                } else {
                    ui.sub = Sub::None
                }
            }
            Op::Reset => {
                if let Some(s) = &self.saved {
                    self.unfinished.clear();
                    self.draft = s.settings.clone();
                }
            }
            Op::Save => {
                if let Some((field, _)) = self.unfinished.first() {
                    ui.notice = "请确认或取消未完成的编辑".into();
                    self.open_input(ui, h, *field);
                } else if let Some(old) = &self.saved {
                    if let Err(err) = self.draft.validate() {
                        ui.notice = err.to_string()
                    } else if old.settings == self.draft {
                        leave = true
                    } else {
                        ui.request(
                            h,
                            Action::Save {
                                previous: old.settings.clone(),
                                next: self.draft.clone(),
                            },
                        )
                    }
                } else {
                    ui.request(h, Action::Read)
                }
            }

            Op::Font => {
                ui.sub = Sub::Fonts;
                ui.offset = 0;
            }
            Op::Choose(i) => {
                if let Some(v) = self.options(ui).get(i).cloned() {
                    if ui.sub == Sub::Adapters {
                        self.draft.adapter = v
                    } else {
                        self.draft.font = v
                    }
                    ui.sub = Sub::None;
                }
            }
            Op::Next if ui.offset + 9 < self.options(ui).len() => ui.offset += 9,
            Op::Step(i, delta) => {
                let (v, min, max) = match i {
                    0 => (&mut self.draft.size, 7, 24),
                    1 => (&mut self.draft.spacing, 0, 10),
                    _ => (&mut self.draft.gap, 0, 40),
                };
                *v = (*v + delta).clamp(min, max);
            }
            Op::Bold => self.draft.bold ^= true,
            Op::SpaceMonitor(change) => self.change(ui, h, change),
            _ => (),
        }
        leave
    }
    unsafe fn change(&mut self, ui: &mut Ui, h: HWND, change: Change) {
        match change {
            Change::Adapter => {
                ui.sub = Sub::Adapters;
                ui.offset = 0;
            }
            Change::Tab(i) => self.tab = i,
            Change::Appearance => self.draft.appearance.enabled ^= true,
            Change::Scene(i) => {
                ui.sub = Sub::Taskbar(i);
                ui.offset = 0;
            }
            Change::Brush(i, mode) => {
                self.draft.appearance.modes[i] = mode;
                ui.sub = Sub::None;
            }
            Change::Refresh(i) => {
                let next = network::INTERVALS[i];
                if self
                    .refresh
                    .is_some_and(|old| cfg!(test) || network::set_interval(old, next))
                {
                    self.refresh = Some(next);
                } else {
                    ui.notice = "刷新间隔未保存，请检查配置".into();
                }
            }
            Change::Item(i) => {
                if !self.draft.order.contains(&i) {
                    self.draft.order.push(i);
                }
            }
            Change::Remove(i) => {
                self.draft.order.retain(|v| *v != i);
                self.unfinished.retain(|(field, _)| *field != Field::Tag(i));
            }
            Change::Edit(f) => self.open_input(ui, h, f),
            Change::Confirm => self.confirm(ui),
            Change::Choice(i, n) => match i {
                0 => {
                    self.draft.place = if n == 3 { 0 } else { n };
                    self.draft.auto_space = n != 3
                }
                1 if n == 3 => self.open_input(ui, h, Field::Color),
                1 => self.draft.ink = n,
                2 => self.draft.units = n,
                _ => self.draft.interval = n,
            },
            Change::Bits => self.draft.bits ^= true,
            Change::AppNetwork => self.draft.app_network ^= true,
            Change::Toggle(i) => self.draft.enabled[i] ^= true,
            Change::History(i) => self.draft.sensor_history[i] ^= true,
            Change::Unit => self.draft.mb ^= true,
            Change::Test => ui.request(h, Action::TestAlert),
            Change::ExportCsv => ui.request(h, Action::ExportCsv),
        }
    }
    fn options(&self, ui: &Ui) -> Vec<String> {
        if ui.sub == Sub::Adapters {
            let mut choices = vec![String::new()];
            if let Some(v) = &self.saved {
                choices.extend_from_slice(&v.adapters)
            }
            if !choices.contains(&self.draft.adapter) {
                choices.push(self.draft.adapter.clone())
            }
            choices
        } else {
            let mut choices = typeface::names();
            choices.insert(0, String::new());
            choices
        }
    }
    fn field_value(&self, f: Field) -> (String, String, i32) {
        match f {
            Field::Tag(i) => (
                format!("{} · 短标签", ITEMS[i]),
                self.draft.labels[i].clone(),
                space_monitor_core::config::LABEL_LIMIT as i32,
            ),
            Field::Color => (
                "文字颜色 · HEX".into(),
                format!("{:06X}", self.draft.color),
                6,
            ),
            Field::Threshold(i) => (
                format!("{} · {}", ALERTS[i], self.draft.unit(i)),
                self.draft.threshold[i].to_string(),
                7,
            ),
            Field::Cooldown => ("提醒间隔 · 秒".into(), self.draft.cooldown.to_string(), 5),
        }
    }
    unsafe fn open_input(&mut self, ui: &mut Ui, h: HWND, f: Field) {
        let (_, mut value, limit) = self.field_value(f);
        let parked = self.unfinished.iter().position(|x| x.0 == f);
        if let Some(i) = parked {
            value.clone_from(&self.unfinished[i].1);
        }
        let s = factor(h);
        let area = match f {
            Field::Tag(i) => {
                let Some(slot) = self.draft.order.iter().position(|&id| id == i) else {
                    return;
                };
                edit_area(item_area(slot))
            }
            _ => Box2(49, 206, 298, 36),
        };
        let r = area.rect(s);
        let field = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide(&value).as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            h,
            0,
            GetModuleHandleW(null()),
            null(),
        );
        if field == 0 {
            ui.notice = "无法打开输入框".into();
            return;
        }
        // An interrupted edit may be resumed by Save from another tab.
        // Keep the draft until the native input has actually been created.
        if let Some(i) = parked {
            self.unfinished.remove(i);
        }
        self.tab = match f {
            Field::Tag(_) => 0,
            Field::Color => 1,
            Field::Threshold(_) | Field::Cooldown => 3,
        };
        let style = style();
        let face = if matches!(f, Field::Tag(_)) {
            &style.font
        } else {
            &style.digits
        };
        let font = typeface::create(
            face,
            (if matches!(f, Field::Tag(_)) { 14. } else { 21. } * s).round() as i32,
            if style.bold { 600 } else { 400 },
        );
        SendMessageW(field, WM_SETFONT, font.raw() as usize, 1);
        SendMessageW(field, EM_SETLIMITTEXT, limit as usize, 0);
        SendMessageW(field, EM_SETSEL, 0, -1);
        ui.field = Some(Input {
            h: field,
            _font: font,
        });
        ui.sub = Sub::Input(f);
    }
    unsafe fn park_field(&mut self, ui: &mut Ui) {
        if let (Sub::Input(f), Some(input)) = (ui.sub, ui.field.take()) {
            let mut text = [0; 64];
            let n = GetWindowTextW(input.h, text.as_mut_ptr(), 64);
            self.unfinished
                .push((f, String::from_utf16_lossy(&text[..n as usize])));
        }
    }
    fn close_input(&mut self, ui: &mut Ui) {
        ui.field.take();
        ui.sub = Sub::None;
    }
    unsafe fn confirm(&mut self, ui: &mut Ui) {
        let (Sub::Input(f), Some(field)) = (ui.sub, ui.field.as_ref()) else {
            return;
        };
        let mut raw = [0; 64];
        let len = GetWindowTextW(field.h, raw.as_mut_ptr(), 64);
        let val = String::from_utf16_lossy(&raw[..len as usize]);
        let mut candidate = self.draft.clone();
        match f {
            Field::Tag(i) => candidate.labels[i] = val,
            Field::Color => {
                if let Some(color) = u32::from_str_radix(&val, 16)
                    .ok()
                    .filter(|_| val.len() == 6)
                {
                    candidate.color = color;
                    candidate.ink = 3
                } else {
                    ui.notice = "请输入六位十六进制颜色".into();
                    return;
                }
            }
            Field::Cooldown => candidate.cooldown = val.parse().unwrap_or(0),
            Field::Threshold(i) => candidate.threshold[i] = val.parse().unwrap_or(0),
        }
        let mut check = candidate.clone();
        if check.order.is_empty() {
            check.order.push(0);
        }
        if let Err(err) = check.validate() {
            ui.notice = err.to_string();
            return;
        }
        self.draft = candidate;
        self.close_input(ui)
    }
    pub(super) fn render(&mut self, ui: &mut Ui, c: &Canvas) {
        let screen = if ui.on_page() { Sub::None } else { ui.sub };
        let title = match screen {
            Sub::Fonts => "选择字体",
            Sub::Numerals => "数字字体",
            Sub::Adapters => "选择网卡",
            Sub::Taskbar(i) => SCENES[i],
            Sub::Input(Field::Color) => "自定义颜色",
            Sub::Input(_) => "编辑数值",
            _ => "机况与任务栏",
        };
        label(
            c,
            Box2(if ui.on_page() { 18 } else { 65 }, 9, 300, 46),
            title,
            20,
            theme().ink,
            DT_LEFT,
            true,
        );

        match screen {
            Sub::Adapters | Sub::Fonts => {
                let current = if ui.sub == Sub::Adapters {
                    &self.draft.adapter
                } else {
                    &self.draft.font
                };
                ui.list(c, self.options(ui), current);
            }
            Sub::Numerals => unreachable!(),
            Sub::Taskbar(i) => self.choose_brush(ui, c, i),
            Sub::Input(f) => {
                let (name, _, _) = self.field_value(f);
                caption(c, 155, &name);
                card(c, 189, 73);
                unsafe { ring(c, Box2(18, 189, 360, 73), 14, theme().strong) }
                ui.button(
                    c,
                    Box2(220, 285, 157, 40),
                    "完成",
                    Op::SpaceMonitor(Change::Confirm),
                    true,
                );
                ui.button(c, Box2(18, 285, 119, 40), "取消", Op::Back, false);
            }
            Sub::None => {
                if self.saved.is_some() {
                    c.surface(Box2(18, 65, 360, 40), theme().even, 11);
                    for (i, (tab, name)) in [
                        (0, "项目"),
                        (1, "排版"),
                        (5, "外观"),
                        (2, "网络"),
                        (4, "应用流量"),
                        (3, "提醒"),
                        (6, "硬件"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let r = Box2(
                            21 + 48 * i as i32 + if i > 4 { 20 } else { 0 },
                            68,
                            if i == 4 { 66 } else { 46 },
                            34,
                        );
                        let selected = self.tab == tab;
                        if ui.target(r, Op::SpaceMonitor(Change::Tab(tab))) || selected {
                            c.surface(
                                r,
                                if selected {
                                    theme().raised()
                                } else {
                                    theme().selected
                                },
                                9,
                            );
                        }
                        label(
                            c,
                            r,
                            name,
                            13,
                            if selected {
                                theme().strong
                            } else {
                                theme().soft
                            },
                            DT_CENTER,
                            selected,
                        );
                    }
                    match self.tab {
                        0 => self.items(ui, c),
                        1 => self.layout(ui, c),
                        5 => self.appearance(ui, c),
                        2 => self.network(ui, c),
                        4 => self.apps(ui, c),
                        6 => self.hardware(ui, c),
                        _ => self.alerts(ui, c),
                    }
                } else {
                    label(
                        c,
                        Box2(20, 211, 356, 48),
                        &ui.notice,
                        14,
                        theme().soft,
                        DT_CENTER,
                        false,
                    );
                }
            }
        }
        ui.footer(c, self.saved.is_some(), "撤销更改");
    }
}
impl Ui {
    fn segment(&mut self, c: &Canvas, y: i32, list: [&str; 4], idx: usize, group: usize) {
        c.surface(Box2(18, y, 360, 40), theme().even, 11);
        for (i, s) in list.iter().enumerate() {
            let a = Box2(21 + 89 * i as i32, y + 3, 87, 34);
            let hot = self.target(a, Op::SpaceMonitor(Change::Choice(group, i)));
            if idx == i || hot {
                c.surface(
                    a,
                    if idx == i {
                        theme().raised()
                    } else {
                        theme().selected
                    },
                    9,
                )
            }
            label(
                c,
                a,
                s,
                13,
                if idx == i {
                    theme().strong
                } else {
                    theme().soft
                },
                DT_CENTER,
                idx == i,
            )
        }
    }
}
