use super::*;
use space_monitor_core::config::{ContrastMode, DisplayMode, DisplayStatus, Spacing};

use std::time::{Duration, Instant};

// Kept independent of the monitor draft. Changing visibility must not
// save, discard or replace pending edits to tags, network or alerts.
#[derive(Default)]
pub(in crate::view::panel) struct Readout {
    pub(in crate::view::panel) hidden: Option<bool>,
    status: Option<DisplayStatus>,
    pending: Option<mpsc::Receiver<Reply>>,
    last: Option<Instant>,
    writing: bool,
}
impl Readout {
    pub(in crate::view::panel) fn delay(&self) -> Duration {
        if self.pending.is_some() {
            return Duration::from_secs(1);
        }
        self.last.map_or(Duration::from_millis(2500), |at| {
            Duration::from_millis(2500).saturating_sub(at.elapsed())
        })
    }
    pub(in crate::view::panel) fn toggle(&mut self, h: HWND, msg: u32) {
        if self.writing {
            return;
        }
        let hide = self.hidden.map(|v| !v);
        self.writing = hide.is_some();
        self.pending = Some(query(&Action::Display(hide), (h, msg)));
    }
    pub(in crate::view::panel) fn refresh(&mut self, h: HWND, msg: u32) -> bool {
        if cfg!(test) {
            self.hidden = Some(false);
            self.status = Some(DisplayStatus {
                mode: DisplayMode::Rotating,
                spacing: Spacing::Fixed,
                contrast: ContrastMode::DarkText,
            });
            return false;
        }
        if let Some(rx) = &self.pending {
            let before = (self.hidden, self.status);
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                Ok(Ok(reply)) => {
                    self.hidden = Some(reply.hidden);
                    self.status = reply.display;
                }
                _ => {
                    self.hidden = None;
                    self.status = None;
                }
            }
            self.pending = None;
            self.last = Some(Instant::now());
            self.writing = false;
            return before != (self.hidden, self.status) || self.hidden.is_none();
        }
        if self
            .last
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(2500))
        {
            self.pending = Some(query(&Action::Display(None), (h, msg)));
        }
        false
    }
    pub(in crate::view::panel) fn description(&self) -> String {
        match self.hidden {
            Some(false) => self
                .status
                .map(summary)
                .unwrap_or_else(|| "读数已启用".into()),
            Some(true) => "读数已隐藏".into(),
            None if self.pending.is_some() => "正在读取显示状态…".into(),
            None => "机况未连接，请重试".into(),
        }
    }
}
fn summary(status: DisplayStatus) -> String {
    let mode = match status.mode {
        DisplayMode::Starting => return "等待读数刷新".into(),
        DisplayMode::NoBar => return "未检测到可用竖栏".into(),
        DisplayMode::WindowUnavailable => return "读数窗口暂不可用".into(),
        DisplayMode::Fullscreen => return "全屏期间暂时隐藏".into(),
        DisplayMode::Measuring => "测量中",
        DisplayMode::NoRoom => "无空位",
        DisplayMode::Visible => "显示中",
        DisplayMode::Rotating => "轮显",
    };
    let spacing = match status.spacing {
        Spacing::Idle => "",
        Spacing::Fixed => "固定位置",
        Spacing::Disabled => "让位关闭",
        Spacing::Ineligible => "不支持让位",
        Spacing::Adjusting => "调整中",
        Spacing::Applied(px) => &format!("让位 +{px}px"),
        Spacing::MissingHost => "无 XAML 宿主",
        Spacing::Unsupported => "未找到端点",
        Spacing::Incompatible => "等待重载",
        Spacing::Component => "组件缺失或异常",
        Spacing::Unavailable => "让位连接失败",
        Spacing::NoAck => "让位未确认",
        Spacing::MissingGrid => "未找到托盘网格",
        Spacing::MarginChanged => "边距被改动",
        Spacing::MarginRefused => "边距设置失败",
        Spacing::Unstable => "布局不稳定",
        Spacing::Padding => "边距异常",
        Spacing::MissingIcons => "缺托盘定位",
    };
    let ink = match status.contrast {
        ContrastMode::Idle => "",
        ContrastMode::Manual => "手选色",
        ContrastMode::LightText => "白字",
        ContrastMode::DarkText => "深色字",
        ContrastMode::Checking => "复测中",
        ContrastMode::NoSample => "取色暂停",
    };
    [mode, spacing, ink]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
#[test]
fn layout_and_pagination_are_independent() {
    let mut status = DisplayStatus {
        mode: DisplayMode::Rotating,
        spacing: Spacing::Applied(74),
        contrast: ContrastMode::NoSample,
    };
    assert_eq!(summary(status), "轮显 · 让位 +74px · 取色暂停");
    status.mode = DisplayMode::Visible;
    status.spacing = Spacing::Incompatible;
    assert_eq!(summary(status), "显示中 · 等待重载 · 取色暂停");
    status.spacing = Spacing::MarginChanged;
    assert_eq!(summary(status), "显示中 · 边距被改动 · 取色暂停");
    status.mode = DisplayMode::Fullscreen;
    assert_eq!(summary(status), "全屏期间暂时隐藏");
}
