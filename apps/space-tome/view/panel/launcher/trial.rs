//! Uninstalled, one-window preview and its shared synthetic data. The real
//! panel handles layout, input, editing, theme updates and configuration.
//! It never needs a resident Frame, keyboard hook, indexer or data service.
use super::*;
use std::sync::Arc;

pub(super) fn populate(s: &mut State, fresh: bool) {
    assert!(s.index.pending.is_none());
    s.stats.day = Local::now().date_naive().to_string();
    let mut snap = space_monitor_core::config::Snapshot::default();
    for (i, v) in [
        "92 KB/s", "1.4 MB/s", "16%", "52%", "8%", "43°", "46°", "35°",
    ]
    .into_iter()
    .enumerate()
    {
        snap.values[i] = v.into()
    }
    s.stats.live = Some(snap);
    s.stats.monitor = Some(Box::new(service::overview::Traffic {
        day: s.stats.day.clone(),
        down: Some(3543348019),
        up: Some(734003200),
        sampled: Some(30840000),
        online: Some(25200000),
        enabled: true,
        hours: [
            Some([
                250, 30, 0, 0, 0, 0, 20, 150, 516, 1950, 840, 1250, 1630, 460, 270, 0, 0, 0, 0, 0,
                0, 0, 0, 0,
            ]),
            Some([60; 24]),
        ],
    }));
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    #[cfg(test)]
    let sta = space_platform::com::Apartment::new().ok();
    for (i, (name, exe)) in [
        ("记事本", "notepad"),
        ("计算器", "calc"),
        ("任务管理器", "Taskmgr"),
        ("资源管理器", "mmc"),
        ("终端", "cmd"),
        ("远程桌面", "mstsc"),
        ("字符映射表", "charmap"),
        ("磁盘清理", "cleanmgr"),
        ("系统信息", "msinfo32"),
        ("性能监视器", "perfmon"),
        ("音量合成器", "sndvol"),
        ("控制面板", "control"),
        ("电话拨号", "dialer"),
    ]
    .into_iter()
    .enumerate()
    {
        let exe = system.join(format!("{exe}.exe"));
        let path = exe.to_string_lossy().to_string();
        let id = path.to_lowercase();
        #[cfg(test)]
        for px in [
            32,
            40,
            48,
            50,
            64,
            (32. * s.scale).round() as i32,
            60,
            78,
            80,
            59,
            45,
            (40. * s.scale).round() as i32,
            (30. * s.scale).round() as i32,
        ] {
            s.icons.images.entry((path.clone(), px)).or_insert_with(|| {
                sta.as_ref()
                    .and_then(|apt| FileIcon::shell(apt, &path, px))
                    .or_else(|| FileIcon::load(&exe))
            });
        }
        if fresh {
            if i < 6 {
                s.cfg.recent.push(id.clone());
            } else {
                s.cfg.pins.push(id.clone());
            }
        }
        s.index.apps.push(Arc::new(Item {
            id,
            path,
            name: name.into(),
            source: Source::App("开始菜单"),
            tokens: vec![name.into()],
        }));
    }
    if fresh {
        s.cfg
            .recent
            .extend(["spacetome:notes".into(), "spacetome:jilu".into()]);
        s.cfg.pins.push("spacetome:layout".into());
        s.cfg.sites.push(prefs::Site {
            folder: String::new(),
            id: "a".into(),
            name: "知乎".into(),
            url: "https://www.zhihu.com/".into(),
        });
        s.cfg.history = vec!["历史记录示例".into(), "33".into()];
    }
    s.index.sync(&s.cfg);
}

// Keep only settings which work on the trial's own launcher or appearance
// files. In particular, never enter the service-backed editors.
pub(super) fn external(op: Op) -> bool {
    // Only local panel actions are safe. New service-backed settings can
    // also be reached through search, so opt them in explicitly.
    !matches!(
        op,
        Op::Desk(_)
            | Op::Back
            | Op::Close
            | Op::Settings
            | Op::Theme
            | Op::Google
            | Op::Files
            | Op::ToggleHistory
            | Op::ClearHistory
            | Op::DeleteHistory(_)
            | Op::ToggleExpand
            | Op::Tab(_)
            | Op::ToolPage(_)
            | Op::Summary(_)
            | Op::Figure(_)
            | Op::Period(_)
            | Op::Slot(..)
            | Op::ToggleMetric(_)
            | Op::Columns(..)
            | Op::PinRows(_)
            | Op::ResetHome
            | Op::ResetDashboard
            | Op::Refresh
            | Op::Command(_)
            | Op::Browse(_)
            | Op::Row(_)
            | Op::Prev
            | Op::Next
            | Op::Retry
            | Op::Filter(_)
            | Op::QuickType(_)
            | Op::ClearFilters
            | Op::Section(Section::Dashboard | Section::Appearance | Section::About)
            | Op::Edit(Editor::Home)
            | Op::ResumeFor(_)
            | Op::SelectTheme(_)
            | Op::Motion(_)
            | Op::Appearance(_)
            | Op::ModulePage(_)
            | Op::ThemePage(_)
            | Op::ClearThemeSearch
            | Op::FollowTheme(..)
            | Op::PinTheme(..)
            | Op::PaperMode(..)
            | Op::ResetAppearance(_)
            | Op::ToggleSummary
            | Op::ToggleRecent
            | Op::TogglePins
            | Op::About(_)
            | Op::Pin(_)
            | Op::SettingHit(_)
            | Op::Plot
    )
}

impl State {
    pub(super) fn show_trial(&mut self) {
        self.preview = Some(
            "书桌试用  ·  示例资料  ·  右键印章换主题，点击贴纸册布置，回到首页按 Esc 退出".into(),
        );
        self.index.fixed = true;
        populate(self, matches!(self.revision, Revision::Known(None)));
        super::super::example_at(690);
        self.reveal(None, false);
    }

    pub(super) fn preview_target(&mut self, label: &str) {
        self.preview = Some(format!(
            "已选中「{label}」  ·  试用窗口只演示主面板，不打开外部应用或服务"
        ));
        self.arrange(false);
    }
}
