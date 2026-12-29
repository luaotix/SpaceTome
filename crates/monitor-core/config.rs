//! Shared contract for the taskbar editor and sampler.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
pub const LABEL_LIMIT: usize = 8;
pub const KEYS: usize = 13;
pub const CHARS: usize = 14;
pub const SCORE: usize = 15;
pub const N: usize = 16;

// Legacy settings store the original thirteen labels as a fixed-length array.
fn read_labels<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[String; N], D::Error> {
    let mut labels = Vec::<String>::deserialize(d)?;
    if labels.len() == KEYS {
        labels.extend(TAG[KEYS..].iter().map(|s| s.to_string()));
    }
    labels
        .try_into()
        .map_err(|_| serde::de::Error::custom("显示标签数量无效"))
}
pub const ITEMS: [&str; N] = [
    "上传速度",
    "下载速度",
    "CPU 占用",
    "内存占用",
    "显卡占用",
    "CPU 温度",
    "显卡温度",
    "硬盘温度",
    "今日流量",
    "今日上传",
    "今日下载",
    "合计网速",
    "已用内存",
    "今日按键数",
    "今日打字数",
    "今日综合指数",
];
pub const TAG: [&str; N] = [
    "↑", "↓", "CPU", "内存", "GPU", "核温", "显温", "盘温", "今日", "传", "收", "↕", "RAM", "键",
    "字", "综",
];
pub const ALERTS: [&str; 6] = [
    "今日流量",
    "内存占用",
    "CPU 温度",
    "显卡温度",
    "硬盘温度",
    "CPU 占用",
];
pub const SCENES: [&str; 7] = [
    "桌面",
    "普通窗口",
    "最大化窗口",
    "开始菜单",
    "搜索",
    "任务视图",
    "节能模式",
];
pub const BRUSHES: [&str; 6] = [
    "跟随当前场景",
    "全透明",
    "薄荷色亚克力",
    "无色亚克力",
    "透明并保留分隔线",
    "系统原样",
];
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Appearance {
    pub enabled: bool,
    pub modes: [u8; 7],
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            enabled: false,
            modes: [1, 2, 2, 5, 3, 5, 0],
        }
    }
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum AppearanceStatus {
    #[default]
    Off,
    Connecting,
    Active(usize),
    Incompatible,
    Conflict,
    Unsupported,
    Failed,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub order: Vec<usize>,
    pub font: String,
    pub size: i32,
    pub bold: bool,
    pub ink: usize,
    pub color: u32,
    pub place: usize,
    pub auto_space: bool,
    pub appearance: Appearance,
    pub interval: usize,
    pub units: usize,
    pub bits: bool,
    pub spacing: i32,
    pub enabled: [bool; 6],
    pub threshold: [u32; 6],
    pub mb: bool,
    pub cooldown: u32,
    #[serde(deserialize_with = "read_labels")]
    pub labels: [String; N],
    pub gap: i32,
    pub adapter: String,
    pub app_network: bool,
    /// CPU temperature, graphics (load and temperature), drive temperature.
    /// Old installations recorded all three. No history is removed on change.
    pub sensor_history: [bool; 3],
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            order: vec![0, 1, 2, 3],
            font: String::new(),
            size: 11,
            bold: true,
            ink: 0,
            color: 0xffffff,
            place: 0,
            auto_space: true,
            appearance: Default::default(),
            interval: 1,
            units: 0,
            bits: false,
            spacing: 0,
            enabled: [false; 6],
            threshold: [100, 95, 90, 80, 80, 95],
            mb: false,
            cooldown: 60,
            labels: TAG.map(String::from),
            gap: 3,
            adapter: String::new(),
            app_network: true,
            sensor_history: [true; 3],
        }
    }
}
#[test]
fn original_labels_and_order_survive() {
    let mut old = Settings::default();
    old.order = vec![12, 8, 1];
    old.labels[8] = "日流".into();
    let mut raw = serde_json::to_value(&old).unwrap();
    raw["labels"].as_array_mut().unwrap().truncate(13);
    raw.as_object_mut().unwrap().remove("sensor_history");
    assert_eq!(serde_json::from_value::<Settings>(raw).unwrap(), old);
    old.order.extend([KEYS, CHARS, SCORE]);
    old.validate().unwrap();
    assert_eq!(
        serde_json::from_value::<Settings>(serde_json::to_value(&old).unwrap()).unwrap(),
        old
    );
}

/// Resolve each hardware query independently of the recording policy.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorPlan {
    pub cpu: bool,
    pub gpu: bool,
    pub load: bool,
    pub disk: bool,
}

impl Settings {
    pub fn taskbar_sensors(&self) -> SensorPlan {
        SensorPlan {
            cpu: self.order.contains(&5),
            gpu: self.order.contains(&6),
            load: self.order.contains(&4),
            disk: self.order.contains(&7),
        }
    }
    pub fn sensor_plan(&self, visible: bool, overview: bool) -> SensorPlan {
        let shown = if visible {
            self.taskbar_sensors()
        } else {
            SensorPlan::default()
        };
        let [cpu, gpu, disk] = self.sensor_history;
        SensorPlan {
            cpu: cpu || self.enabled[2] || shown.cpu || overview,
            gpu: gpu || self.enabled[3] || shown.gpu || overview,
            load: gpu || shown.load || overview,
            disk: disk || self.enabled[4] || shown.disk || overview,
        }
    }
    pub fn activity(&self) -> [bool; 3] {
        [KEYS, CHARS, SCORE].map(|i| self.order.contains(&i))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.appearance
                .modes
                .iter()
                .enumerate()
                .all(|(i, &v)| v < 6 && (v > 0 || i == 6)),
            "任务栏外观无效"
        );
        ensure!(
            self.labels.iter().all(
                |s| s.encode_utf16().count() <= LABEL_LIMIT && !s.chars().any(char::is_control)
            ),
            "标签过长或含控制字符"
        );
        ensure!(
            !self.order.is_empty()
                && self
                    .order
                    .iter()
                    .enumerate()
                    .all(|(i, id)| *id < N && !self.order[..i].contains(id)),
            "请至少选择一项显示内容"
        );
        ensure!(
            (7..=24).contains(&self.size)
                && (0..=10).contains(&self.spacing)
                && (0..=40).contains(&self.gap),
            "字号范围 7–24，行距 0–10，边距 0–40"
        );
        ensure!(
            self.ink <= 3
                && self.place <= 2
                && self.interval <= 3
                && self.units <= 3
                && self.font.encode_utf16().count() < 32,
            "显示设置无效"
        );
        for (i, t) in self.threshold.iter().enumerate() {
            let max = match i {
                0 => 1_000_000,
                1 | 5 => 100,
                _ => 150,
            };
            ensure!((1..=max).contains(t), "{}的范围为 1–{}", ALERTS[i], max);
        }
        ensure!(
            (1..=86400).contains(&self.cooldown),
            "提醒间隔为 1–86400 秒"
        );
        Ok(())
    }
    pub fn millis(&self) -> u128 {
        [500, 1000, 2000, 5000][self.interval]
    }
    pub fn unit(&self, i: usize) -> &'static str {
        match i {
            0 => {
                if self.mb {
                    "MB"
                } else {
                    "GB"
                }
            }
            1 | 5 => "%",
            _ => "°C",
        }
    }
}

/// A volatile summary of the last display tick. No handles, application names,
/// sensor values or screen contents cross the settings pipe.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DisplayStatus {
    pub mode: DisplayMode,
    pub spacing: Spacing,
    pub contrast: ContrastMode,
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    #[default]
    Starting,
    NoBar,
    Measuring,
    NoRoom,
    WindowUnavailable,
    Fullscreen,
    Visible,
    Rotating,
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Spacing {
    #[default]
    Idle,
    Fixed,
    Disabled,
    Ineligible,
    Adjusting,
    Applied(i32),
    MissingHost,
    Unsupported,
    Incompatible,
    Component,
    Unavailable,
    NoAck,
    MissingGrid,
    MarginChanged,
    MarginRefused,
    Unstable,
    Padding,
    MissingIcons,
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContrastMode {
    #[default]
    Idle,
    Manual,
    LightText,
    DarkText,
    Checking,
    NoSample,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Link {
    pub alias: String,
    pub description: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Snapshot {
    #[serde(default)]
    pub appearance: AppearanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<crate::apps::Network>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<DisplayStatus>,
    #[serde(default)]
    pub hidden: bool,
    pub settings: Settings,
    pub adapters: Vec<String>,
    pub values: [String; N],
}
#[derive(Serialize, Deserialize)]
pub enum Action {
    // Only settings and the network selector need adapter discovery.
    Read,
    Live,
    // An expanded overview temporarily consumes all hardware readings.
    Dashboard,
    Link,
    Network,
    Save { previous: Settings, next: Settings },
    TestAlert,
    // None reads the session override. It never changes persisted placement.
    Display(Option<bool>),
    ExportCsv,
}
pub type Reply = std::result::Result<Snapshot, String>;

#[test]
fn history_display_alerts_and_dashboard_make_independent_requests() {
    let mut c = Settings::default();
    let all = c.sensor_plan(false, false);
    assert!(all.cpu && all.gpu && all.load && all.disk);
    c.sensor_history = [false; 3];
    assert_eq!(c.sensor_plan(true, false), SensorPlan::default());
    assert_eq!(c.sensor_plan(false, true), all);
    c.order = vec![4, 5];
    c.enabled[4] = true;
    assert_eq!(
        c.sensor_plan(true, false),
        SensorPlan {
            cpu: true,
            gpu: false,
            load: true,
            disk: true
        }
    );
    c.enabled[3] = true;
    assert_eq!(
        c.sensor_plan(false, false),
        SensorPlan {
            gpu: true,
            disk: true,
            ..Default::default()
        }
    );
    c.enabled = [false; 6];
    c.sensor_history[1] = true;
    assert_eq!(
        c.sensor_plan(false, false),
        SensorPlan {
            gpu: true,
            load: true,
            ..Default::default()
        }
    );
}

#[cfg(test)]
#[test]
fn label_limit_matches_native_edit() {
    let mut settings = Settings::default();
    for (label, valid) in [
        ("12345678", true),
        ("123456789", false),
        ("1234567🌳", false),
        ("a\nb", false),
    ] {
        settings.labels[0] = label.into();
        assert_eq!(settings.validate().is_ok(), valid);
    }
}

#[test]
fn appearance_defaults_and_validation() {
    let mut s: Settings = serde_json::from_str("{}").unwrap();
    assert!(!s.appearance.enabled);
    s.appearance.enabled = true;
    s.appearance.modes = [1, 5, 2, 5, 3, 3, 0];
    s.validate().unwrap();
    assert_eq!(
        serde_json::from_slice::<Settings>(&serde_json::to_vec(&s).unwrap()).unwrap(),
        s
    );
    for i in 0..7 {
        let mut bad = s.clone();
        bad.appearance.modes[i] = if i == 6 { 6 } else { 0 };
        assert!(bad.validate().is_err());
    }
}
