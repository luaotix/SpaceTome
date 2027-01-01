//! Pointer capture, divider dragging and delayed, non-activating tooltips.
use super::*;
use chrome::*;

pub const SHOW_TIP: usize = 8;
pub const HIDE_TIP: usize = 9;

pub(super) use space_platform::hint::Popup as Tip;
use space_platform::hint::{Content, Style};

pub(super) fn hint_style(dpi: i32) -> Style<'static> {
    Style {
        scale: dpi as f64 / 96.,
        face: "Microsoft YaHei UI",
        size: 14,
        bold: false,
        surface: skin::controls().map_or(0xf7f9fc, |p| p.card),
        paper: skin::controls().is_some_and(|p| p.tactile()),
        border: skin::ui().line,
        ink: skin::ui().text,
        muted: skin::ui().ink,
        motion: skin::motion(),
        wash: skin::controls().and_then(|p| p.surface(0)),
        key_bg: skin::ui().hover,
        key_ink: skin::ui().accent,
    }
}
impl App {
    pub(super) unsafe fn hide_tip(&mut self) {
        self.tip.cancel(self.h, SHOW_TIP);
        KillTimer(self.h, HIDE_TIP);
    }
    pub(super) unsafe fn set_hover(&mut self, next: Option<Action>) {
        if self.hover == next {
            return;
        }
        let old = std::mem::replace(&mut self.hover, next);
        self.hide_tip();
        if let Some(Action::Scroll(i)) = old {
            self.pulse(i);
        }
        if let Some(Action::Scroll(i)) = next {
            self.pulse(i);
        } else if next.is_some() && self.pressed.is_none() && self.moving.is_none() {
            self.tip.arm(self.h, SHOW_TIP);
        }
        // Hover changes colors only. Keep the valid hit map.
        InvalidateRect(self.h, null(), 0);
    }
    pub(super) unsafe fn show_tip(&mut self) {
        if self.tip.ready(self.h, SHOW_TIP) {
            if let Some(pt) = Tip::pointer(self.h) {
                self.show_tip_at(pt);
            }
        }
    }
    pub(super) unsafe fn show_tip_at(&mut self, cursor: POINT) {
        let Some(a) = self.hover else {
            return;
        };
        if self.menu_open
            || self.pressed.is_some()
            || self.moving.is_some()
            || self.ime
            || GetCapture() != 0
            || self.zone(cursor.x, cursor.y) != Some(a)
        {
            return;
        }
        let Some(&(r, _)) = self
            .hits
            .zones
            .iter()
            .find(|(b, action)| *action == a && inside(*b, cursor.x, cursor.y))
        else {
            return;
        };
        let d = &self.docs[&self.current_file()];
        let (from, to) = edit::range(d.h);
        let hint = match a {
            Action::Tab(0) => Content::new(format!(
                "主便笺 · {}",
                if self.docs.get(MAIN).is_some_and(|d| d.dirty) {
                    "未保存"
                } else {
                    "已保存"
                }
            ))
            .detail("切换到固定主便笺"),
            Action::Tab(1) => Content::new("双栏便笺")
                .detail("滚轮同步滚动，Shift + 滚轮单独滚动\nCtrl + S 保存当前栏"),
            Action::Tab(i) => {
                let Some(tab) = self.session.tabs.get(i) else {
                    return;
                };
                let names = tab
                    .files
                    .iter()
                    .map(|file| {
                        format!(
                            "{file}{}",
                            if self.docs.get(file).is_some_and(|d| d.dirty) {
                                "（未保存）"
                            } else {
                                ""
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Content::new(names).detail("右键重命名或删除当前文件\n中键或 Ctrl + W 关闭标签")
            }
            Action::Swap => Content::new("交换左右栏").detail("内容、字号、背景和阅读位置一起交换"),
            Action::Menu(MenuKind::Split) => {
                Content::new("分栏与文件").detail("查看各栏文件，添加分栏或更换、移出文件")
            }
            Action::Menu(MenuKind::Files) => {
                Content::new("新建或打开便笺").detail("Ctrl + N 快速新建")
            }
            Action::Menu(MenuKind::Font) => Content::new(format!("字号 · {} pt", d.prefs.size))
                .detail("在正文中按住 Ctrl 滚动滚轮也可调节字号"),
            Action::Menu(MenuKind::Paper) => Content::new(if skin::reading().is_some() {
                "整窗跟随中 · 在模块外观中恢复纸张".into()
            } else {
                format!("背景 · {}", PAPERS[d.prefs.paper].0)
            })
            .detail("调整当前栏的底色或纸纹"),
            Action::Menu(MenuKind::More) if self.helping => {
                Content::new("更多选项").detail("保存或恢复便笺窗口的位置和大小")
            }
            Action::Menu(MenuKind::More) => Content::new("更多选项").detail(format!(
                "段间距（{} pt）与窗口位置\nCtrl + Shift + L 显示或隐藏段号",
                d.prefs.gap as f32 / 2.
            )),
            Action::Pin => Content::new(if self.pinned {
                "取消窗口置顶"
            } else {
                "窗口置顶"
            })
            .keys("Ctrl + T"),
            Action::Minimize => Content::new("最小化").detail("点击任务栏图标或使用便笺唤出键恢复"),
            Action::Help => Content::new("快捷键速查").keys("F1"),
            Action::Clean => Content::new(format!(
                "清理空白行（{}）",
                if from != to { "选区" } else { "全文" }
            ))
            .keys("Ctrl + E")
            .detail("删除完整空白行，保留文字和换行\nCtrl + Z 撤销，Ctrl + S 保存"),
            Action::Counter if self.helping => Content::new("快捷键与操作速查（只读）")
                .detail("按 Esc 或 F1 返回便笺，拖动这里可移动窗口"),
            Action::Counter => {
                let t = self.session.tab();
                let mut counts = t
                    .files
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let part = match t.files.len() {
                            1 => "全文",
                            2 => ["左栏", "右栏"][i],
                            _ => ["左栏", "中栏", "右栏"][i],
                        };
                        format!("{part} {}", grouped(self.docs[name].view.total))
                    })
                    .collect::<Vec<_>>()
                    .join("，");
                if from != to {
                    counts.push_str(&format!("，选中 {}", grouped(d.view.selected(from, to))));
                }
                Content::new(counts)
                    .detail("含标点，不计空白及 Markdown 格式标记\n拖动这里可移动窗口")
            }
            Action::Meter => Content::new("窗口不透明度").keys("Win + 滚轮"),
            Action::Gutter(..) => Content::new("段号与标记").detail(
                "点击添加或取消段落标记，自动折行不另编号\nCtrl + Shift + L 显示或隐藏当前文档段号",
            ),
            Action::Find(-1) => Content::new("上一处").keys("Shift + 回车"),
            Action::Find(_) => Content::new("下一处").keys("回车"),
            Action::EndFind => Content::new("关闭查找")
                .keys("Esc")
                .detail("也可以按 Ctrl + F 关闭"),
            _ => return,
        };
        self.tip
            .show(self.h, r, cursor, hint_style(self.dpi), &hint);
    }
    pub(super) unsafe fn pointer_down(&mut self, x: i32, y: i32, double: bool) {
        self.hide_tip();
        let target = self.zone(x, y);
        match target {
            Some(Action::Divider(i)) if double && !self.ime => {
                self.session.tab_mut().balance();
                self.layout();
                self.show_ratio(i);
                self.later(TIMER_SESSION, 500);
            }
            Some(a @ (Action::Divider(_) | Action::Gutter(..))) => self.action(a),
            Some(Action::Scroll(i)) if !self.ime => {
                if let Some(thumb) = self.hits.thumbs[i] {
                    self.scroll.drag = Some((i, thumb.grab(y)));
                    SetCapture(self.h);
                    self.set_hover(target);
                    self.drag_thumb(y);
                }
            }
            Some(Action::Counter) | None if y < self.toolbar => {
                if double {
                    ShowWindow(
                        self.h,
                        if IsZoomed(self.h) != 0 {
                            SW_RESTORE
                        } else {
                            SW_MAXIMIZE
                        },
                    );
                    self.layout();
                } else {
                    ReleaseCapture();
                    SendMessageW(self.h, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                }
            }
            Some(Action::Meter | Action::Scroll(_)) | None => {}
            Some(a) => {
                self.pressed = Some(a);
                self.set_hover(target);
                SetCapture(self.h);
                self.repaint();
            }
        }
    }
    pub(super) unsafe fn pointer_move(&mut self, x: i32, y: i32) {
        if let Some(i) = self.moving {
            if !self.has_divider(i) || GetCapture() != self.h {
                self.pointer_up(0, 0, false);
                return;
            }
            let w = client(self.h).right;
            let (space, min) = self.pane_space(w);
            let div = self.divider();
            let snap = self.s(24);
            let tab = self.session.tab_mut();
            if space < 1 || i >= tab.edges.len() {
                return;
            }
            let lo = if i == 0 {
                0
            } else {
                (tab.edges[i - 1] * space + 500) / 1000
            };
            let hi = tab
                .edges
                .get(i + 1)
                .map_or(space, |v| (v * space + 500) / 1000);
            let mut px = x - i as i32 * div;
            let target =
                (space * (i as i32 + 1) + tab.files.len() as i32 / 2) / tab.files.len() as i32;
            if (px - target).abs() <= snap {
                px = target;
            }
            let min = min.min((hi - lo) / 2);
            tab.edges[i] =
                ((px.clamp(lo + min, hi - min) * 1000 + space / 2) / space).clamp(70, 929);
            self.layout();
            self.show_ratio(i);
            return;
        }
        if self.scroll.drag.is_some() {
            self.drag_thumb(y);
            return;
        }
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.h,
            dwHoverTime: 0,
        };
        TrackMouseEvent(&mut track);
        self.tip.moved(self.h, POINT { x, y });
        let target = self.zone(x, y);
        self.set_hover(target);
    }
    unsafe fn show_ratio(&mut self, index: usize) {
        if !self.has_divider(index) {
            return;
        }
        let w = client(self.h).right;
        let (space, _) = self.pane_space(w);
        let n = self.session.tab().files.len();
        let widths = (0..n)
            .map(|i| {
                let (l, r) = self.pane_span(i, w);
                ((r - l) * 100 + space / 2) / space.max(1)
            })
            .collect::<Vec<_>>();
        let value = if n == 2 {
            format!("{} ∶ {}", widths[0], 100 - widths[0])
        } else if widths.iter().all(|n| *n == 33 || *n == 34) {
            "1 ∶ 1 ∶ 1".into()
        } else {
            format!(
                "{} ∶ {} ∶ {}",
                widths[0],
                widths[1],
                100 - widths[0] - widths[1]
            )
        };
        let x = self.pane_span(index, w).1 - self.s(if n == 2 { 28 } else { 44 });
        let mut cursor = POINT { x, y: self.toolbar };
        if GetCursorPos(&mut cursor) != 0 {
            ScreenToClient(self.h, &mut cursor);
        }
        self.tip.show(
            self.h,
            area(x, self.toolbar, x + 1, self.toolbar),
            cursor,
            hint_style(self.dpi),
            &Content::new(value),
        );
        self.later(HIDE_TIP, 850);
    }
    pub(super) unsafe fn pointer_up(&mut self, x: i32, y: i32, clicked: bool) {
        let pressed = self.pressed.take();
        let scroll = self.scroll.drag.take();
        let moving = self.moving.take().is_some();
        if pressed.is_none() && scroll.is_none() && !moving {
            return;
        }
        if GetCapture() == self.h {
            ReleaseCapture();
        }
        let target = if clicked { self.zone(x, y) } else { None };
        self.set_hover(target);
        if let Some((i, _)) = scroll {
            self.pulse(i);
        }
        if moving {
            self.later(TIMER_SESSION, 500);
        }
        self.repaint();
        if let Some(a) = pressed.filter(|&a| Some(a) == target) {
            self.action(a);
        }
    }
}
