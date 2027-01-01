//! Delayed hints are visual only. A number can be used on the very first keydown.
use super::*;
use space_platform::hint::{Content, Popup, Style as HintStyle};
use space_theme::icons::{self, Transition};

pub(super) const NUMBERS: usize = 16;
pub(super) const TIP: usize = 17;
pub(super) const ICONS: usize = 18;
#[derive(Default)]
pub(super) struct Feedback {
    pub active: Option<usize>,
    pending: Option<(usize, Instant)>,
    pub tip: Popup,
    icons: Vec<(Op, Transition)>,
    pub(super) ticking: bool,
}

impl State {
    fn icon_state(&self, op: Op) -> icons::State {
        let hovered = self.hover == Some(op);
        icons::State {
            hovered,
            selected: match op {
                Op::Files => self.file_mode,
                Op::Google => self.scope == Scope::Google,
                Op::ToggleHistory => self.page == Page::History,
                _ => false,
            },
            pressed: hovered && self.down.is_some_and(|(held, _, _)| held == op),
            disabled: false,
        }
    }
    pub(super) fn icon_frame(&self, op: Op) -> icons::Frame {
        self.feedback
            .icons
            .iter()
            .find(|(a, _)| *a == op)
            .map_or_else(
                || {
                    icons::State {
                        pressed: false,
                        ..self.icon_state(op)
                    }
                    .frame()
                },
                |(_, icon)| icon.frame(),
            )
    }
    pub(super) fn stop_icons(&mut self) {
        self.desk.animation = None;
        self.feedback.icons.clear();
        if std::mem::take(&mut self.feedback.ticking) {
            unsafe {
                KillTimer(self.h, ICONS);
            }
        }
    }
    // The artwork clock may be off or suspended while typing. Only controls
    // whose state changes request frames, without waking the data sampler.
    pub(super) fn sync_icons(&mut self, motion: space_theme::Motion) {
        if motion == space_theme::Motion::Off || !self.visible || self.h == 0 || self.modal {
            self.stop_icons();
            return;
        }
        self.feedback
            .icons
            .retain(|(op, _)| self.hits.iter().any(|h| h.icon && h.op == *op));
        let now = Instant::now();
        for hit in self.hits.iter().filter(|h| h.icon) {
            let target = self.icon_state(hit.op);
            if let Some((_, icon)) = self.feedback.icons.iter_mut().find(|(op, _)| *op == hit.op) {
                icon.set(target, motion, now);
            } else if target != icons::State::default() {
                let mut icon = Transition::default();
                icon.set(target, motion, now);
                self.feedback.icons.push((hit.op, icon));
            }
        }
        self.feedback
            .icons
            .retain(|(_, icon)| icon.running() || icon.frame() != icons::Frame::default());
        let moving = self.desk.animation.is_some()
            || self.feedback.icons.iter().any(|(_, icon)| icon.running());
        if moving && !self.feedback.ticking {
            if !space_platform::gdi::motion::allowed()
                || unsafe { SetTimer(self.h, ICONS, 16, None) } == 0
            {
                self.stop_icons();
                return;
            }
            self.feedback.ticking = true;
        } else if !moving && self.feedback.ticking {
            unsafe {
                KillTimer(self.h, ICONS);
            }
            self.feedback.ticking = false;
        }
    }
    pub(super) fn advance_icons(&mut self, now: Instant) {
        if !self.feedback.ticking {
            return;
        }
        if self.desk.advance(now) {
            self.invalidate()
        }
        let mut moving = self.desk.animation.is_some();
        for i in 0..self.feedback.icons.len() {
            let (op, icon) = &mut self.feedback.icons[i];
            if icon.running() {
                icon.advance(now);
                moving |= icon.running();
                let dirty = *op;
                self.damage(Some(dirty));
            }
        }
        if !moving {
            unsafe {
                KillTimer(self.h, ICONS);
            }
            self.feedback.ticking = false;
        }
    }

    pub(super) fn number_masks(&self) -> [u32; 2] {
        if self.decorating()
            || self.display().is_some()
            || self.page == Page::Settings
            || self.scope == Scope::Google && self.page == Page::Main
        {
            [0, 0]
        } else if self.quick() {
            [
                if self.cfg.show_recent {
                    self.key_for(hotkey::RECENT).mods
                } else {
                    0
                },
                if self.cfg.show_pins {
                    self.key_for(hotkey::FIXED).mods
                } else {
                    0
                },
            ]
        } else {
            [self.key_for(hotkey::RESULTS).mods, 0]
        }
    }
    pub(super) fn number_index(&self, group: usize, pos: usize) -> Option<usize> {
        if pos >= 10 || self.number_masks().get(group).copied().unwrap_or(0) == 0 {
            return None;
        }
        if self.quick() {
            let top = self.results.top;
            let (start, end) = if group == 0 {
                (0, top)
            } else {
                (top, self.count())
            };
            (start + pos < end).then_some(start + pos)
        } else {
            (pos < self.count()).then_some(pos)
        }
    }
    pub(super) fn choose_number(&mut self, group: usize, pos: usize) {
        self.layer(None);
        if let Some(i) = self.number_index(group, pos) {
            self.results.selected = i;
            self.hover = None;
            self.invalidate();
            self.perform(Op::Row(i));
        }
    }
    pub(super) fn layer(&mut self, group: Option<usize>) {
        if let Some(g) = group.filter(|&i| i < 2 && self.quick() && self.number_masks()[i] != 0) {
            self.dismiss_tip();
            if let Some(previous) = self.feedback.active {
                if previous != g {
                    self.feedback.active = Some(g);
                    self.feedback_changed();
                }
            } else if let Some((slot, _)) = &mut self.feedback.pending {
                *slot = g;
            } else {
                let delay = self.cfg.number_delay;
                self.feedback.pending =
                    Some((g, Instant::now() + Duration::from_millis(delay.into())));
                if self.h != 0 {
                    unsafe {
                        SetTimer(self.h, NUMBERS, delay, None);
                    }
                }
            }
        } else {
            if self.feedback.pending.take().is_some() && self.h != 0 {
                unsafe {
                    KillTimer(self.h, NUMBERS);
                }
            }
            if self.feedback.active.take().is_some() {
                self.feedback_changed();
            }
        }
    }
    fn feedback_changed(&mut self) {
        if self.on_desk() {
            self.desk.animation = None;
            self.desk_rehit();
        } else {
            self.invalidate();
        }
    }
    pub(super) fn layer_slot(&self) -> Option<usize> {
        self.feedback
            .active
            .or_else(|| self.feedback.pending.map(|(slot, _)| slot))
    }
    pub(super) fn dismiss_tip(&mut self) {
        self.feedback.tip.cancel(self.h, TIP);
    }
    pub(super) fn tip_for(&self, op: Op) -> Option<Content> {
        let (label, key) = match op {
            Op::Desk(desk::Action::Open(0)) => ("最近使用", hotkey::RECENT),
            Op::Desk(desk::Action::Open(_)) => ("已固定", hotkey::FIXED),
            Op::Desk(desk::Action::Arrange) => {
                return Some(
                    Content::new("布置书桌").detail(if self.desk_draft.is_some() {
                        "继续上次未完成的布置"
                    } else {
                        "移动文具、添加贴纸和小摆件"
                    }),
                )
            }
            Op::Desk(desk::Action::Pick(id)) if id.decoration().is_some() => {
                return Some(
                    Content::new(desk::COLLECTION[id.decoration()?].1)
                        .detail("拖动摆放，左右键旋转，Delete 移除"),
                )
            }
            Op::Desk(desk::Action::Pick(_)) => {
                return Some(
                    Content::new("拖动摆放").detail("拖到另一件文具中心，两边都放得下就会交换位置"),
                )
            }
            Op::Desk(desk::Action::Add(id)) => {
                return Some(Content::new(desk::COLLECTION[id.decoration()?].1))
            }
            Op::Tab(Tab::Tools) if self.on_desk() => return Some(Content::new("全部工具")),
            Op::Command(id) if self.on_desk() => {
                return Some(
                    Content::new(catalog::title(id))
                        .keys(catalog::shortcut(id).unwrap_or_default()),
                )
            }
            Op::Row(i) | Op::Filter(i) => {
                let mut tip = if self.page == Page::History {
                    Content::new(self.cfg.history.get(i)?)
                } else if self.picker.is_some() {
                    Content::new(&self.choices.get(self.results.start + i)?.name)
                } else {
                    let item = self.results.rows.get(i)?;
                    let mut content = Content::new(&item.name);
                    if matches!(item.source, Source::SnippetTag { .. }) {
                        content.detail = item.hint();
                    }
                    content
                };
                let group = usize::from(self.quick() && i >= self.results.top);
                let pos = if group == 1 { i - self.results.top } else { i };
                let mask = self.number_masks()[group];
                if pos < 10 && mask != 0 && !(actions::disabled() && mask > prefs::SPACE) {
                    tip.keys = prefs::key(mask, 48 + ((pos + 1) % 10) as u32).label();
                }
                return Some(tip);
            }
            Op::ToggleExpand => (
                if self.display().is_some() {
                    "返回首页"
                } else {
                    "概览"
                },
                hotkey::OVERVIEW,
            ),
            Op::Files => ("Everything 文件搜索", hotkey::FILES),
            Op::Google => ("Google 搜索", hotkey::WEB),
            Op::Settings => ("设置", hotkey::OPTIONS),
            Op::ToggleHistory => ("搜索历史", hotkey::HISTORY),
            Op::Choose(Picker::Location) => ("选择搜索位置", hotkey::LOCATION),
            Op::Choose(Picker::Kind) => ("选择文件类型", hotkey::KIND),
            Op::ClearFilters => ("重置筛选", hotkey::RESET_FILTER),
            Op::Close => return Some(Content::new("关闭设置")),
            Op::Back => return Some(Content::new("返回上一级").keys("Esc")),
            Op::Refresh => return Some(Content::new("刷新数据")),
            Op::Command(frame::TRAY_MENU) => return Some(Content::new("更多操作")),
            Op::SiteMenu(sites::Menu::Assign) => return Some(Content::new("选择网站分组")),
            Op::NumberDelay(0) => {
                return Some(Content::new("恢复默认延迟").detail("按住 180 毫秒后显示编号"))
            }
            Op::DeleteHistory(_) => return Some(Content::new("删除这条搜索记录")),
            Op::Up(_) => return Some(Content::new("上移")),
            Op::Down(_) => return Some(Content::new("下移")),
            Op::Remove(_) => return Some(Content::new("移除")),
            Op::ResetFunction(id) => {
                let mut tip = Content::new(format!("恢复「{}」默认键位", shortcuts::name(id)));
                let default = shortcuts::default_key(id);
                if default != prefs::NONE {
                    tip.keys = default.label();
                }
                return Some(tip);
            }
            Op::Command(id)
                if self.display().is_some()
                    && hotkey::GLOBALS.iter().any(|&n| u16::from(n) == id) =>
            {
                return Some(
                    Content::new(catalog::title(id))
                        .keys(catalog::shortcut(id).unwrap_or_default()),
                );
            }
            Op::Summary(i) => {
                let metric = self.cfg.summary.get(i)?;
                let to = match metric {
                    Metric::Keys | Metric::Typed => "查看今日概览",
                    Metric::Clicks => "查看键迹统计",
                    Metric::Writing => "打开每日写作",
                    _ => "查看机况",
                };
                return Some(Content::new(metric.label().0).detail(to));
            }
            _ => return None,
        };
        let k = self.key_for(key);
        let mut tip = Content::new(label);
        if k != prefs::NONE {
            tip.keys = k.label();
        }
        if self.on_desk() {
            tip = match op {
                Op::Settings => tip.detail("左键打开设置，右键切换主题"),
                Op::Desk(desk::Action::Open(_)) if !tip.keys.is_empty() => {
                    tip.detail("按住显示编号，接数字键直接打开")
                }
                _ => tip,
            };
        }
        Some(tip)
    }
    pub(super) fn arm_tip(&mut self) {
        self.dismiss_tip();
        if self.down.is_none()
            && self.layer_slot().is_none()
            && !self.composing
            && !self.modal
            && !self.drag
            && self.hover.and_then(|op| self.tip_for(op)).is_some()
        {
            self.feedback.tip.arm(self.h, TIP);
        }
    }
    pub(super) fn tip_timer(&mut self, pt: Option<POINT>) {
        if !self.feedback.tip.ready(self.h, TIP)
            || !self.visible
            || self.composing
            || self.modal
            || self.drag
            || self.down.is_some()
            || self.layer_slot().is_some()
        {
            return;
        }
        let Some(pt) = pt else {
            return;
        };
        let (x, y) = (
            (pt.x as f64 / self.scale).floor() as i32,
            (pt.y as f64 / self.scale).floor() as i32,
        );
        let Some(hit) = self.at(x, y).filter(|hit| Some(hit.op) == self.hover) else {
            return;
        };
        let Some(text) = self.tip_for(hit.op) else {
            return;
        };
        let area = hit.area.rect(self.scale);
        let face = self.typography();
        let style = self.hint_style(&face);
        self.feedback.tip.show(self.h, area, pt, style, &text);
    }
    pub(super) fn recolor_tip(&mut self) {
        if self.feedback.tip.visible() {
            let face = self.typography();
            let style = self.hint_style(&face);
            self.feedback.tip.recolor(style);
        }
    }
    fn hint_style<'a>(&self, face: &'a Style) -> HintStyle<'a> {
        let p = draw::palette(&self.theme);
        HintStyle {
            scale: self.scale,
            face: &face.font,
            size: face.text_size(13),
            bold: face.bold,
            surface: p.card,
            border: p.rim,
            ink: p.ink,
            muted: p.soft,
            motion: self
                .appearance
                .settings()
                .resolve(space_theme::Module::Host)
                .rim()
                .level(),
            wash: p.surface(0),
            paper: p.tactile(),
            key_bg: p.selected,
            key_ink: p.strong,
        }
    }
    pub(super) fn feedback_timer(&mut self, id: usize) {
        if id == ICONS {
            self.advance_icons(Instant::now());
            return;
        }
        if id == TIP {
            self.tip_timer(Popup::pointer(self.h));
            return;
        }
        unsafe {
            KillTimer(self.h, id);
        }
        let Some((_, at)) = self.feedback.pending else {
            return;
        };
        if let Some(left) = at.checked_duration_since(Instant::now()) {
            unsafe {
                SetTimer(self.h, id, (left.as_millis() as u32).max(10), None);
            }
            return;
        }
        if !self.visible || self.composing || self.modal || self.drag || self.down.is_some() {
            self.layer(None);
            self.dismiss_tip();
            return;
        }
        self.feedback.active = self.feedback.pending.take().map(|v| v.0);
        self.feedback_changed();
    }
}
