//! Host command identities. IDs shared with the input catalogue are stable across
//! launchers, shortcuts, menus and recorded history. Slugs address pinned items.
use crate::{frame, view};
pub(crate) const WORD: u16 = 47;
pub(crate) const THIRD: u16 = 43;
pub(crate) const SETTINGS: u16 = 54;
pub(crate) const EXPAND: u16 = 402;
pub(crate) const MIXER: u16 = 51;
pub(crate) const RUN_STATE: u16 = 404;
pub(crate) const WRITING: u16 = 405;
pub(crate) const SOUND_HISTORY: u16 = 406;
pub(crate) const STORAGE: u16 = 407;
pub(crate) const MACHINE: u16 = 52;
pub(crate) const DASHBOARD: u16 = 410;
pub(crate) const SITE: u16 = 411;
pub(crate) const FILES: u16 = 412;
pub(crate) const DISPLAY: u16 = 413;
pub(crate) const ADAPTER: u16 = 414;
pub(crate) const TRAFFIC: u16 = 415;
pub(crate) const HOTKEY: u16 = 416;
pub(crate) const KEY_MODES: u16 = 417;
pub(crate) const SNIPPETS: u16 = 50;
pub(crate) const NEW_SNIPPET: u16 = 419;
pub(crate) const FAVORITES: u16 = 420;
pub(crate) const SNIPPET_PREFS: u16 = 421;

pub(crate) const COLOR_STUDIO: u16 = 422;
pub(crate) const CLIP: u16 = 423;
pub(crate) const CLIP_EMOJI: u16 = 424;
pub(crate) const CLIP_SYMBOLS: u16 = 425;
pub(crate) const CLIP_KEYS: u16 = 426;
pub(crate) const CLIP_KAOMOJI: u16 = 427;
pub(crate) const CLIP_STATS: u16 = 428;
pub(crate) const PICK_COLOR: u16 = 55;

pub(crate) const GLOBALS: [u8; 13] = [
    0,
    frame::HELP_ACTION as u8,
    frame::SPACE_NOTES_ACTION as u8,
    SNIPPETS as u8,
    MIXER as u8,
    frame::JILU_ACTION as u8,
    frame::SPACE_LAYOUT_ACTION as u8,
    MACHINE as u8,
    view::APP_NETWORK as u8,
    SETTINGS as u8,
    PICK_COLOR as u8,
    WORD as u8,
    THIRD as u8,
];

pub(crate) struct Command {
    pub id: u16,
    pub slug: &'static str,
    pub name: &'static str,
    pub aliases: &'static str,
}
macro_rules! commands {
    ($(($id:expr, $slug:literal, $name:literal, $aliases:literal $(,)?)),+ $(,)?) => {
        pub(crate) static ALL: &[Command] = &[$(Command { id:$id, slug:$slug, name:$name, aliases:$aliases }),+];
    };
}
commands![
    (
        frame::HELP_ACTION,
        "guide",
        "快捷键速查",
        "操作表 键控 help SpaceKeys",
    ),
    (
        frame::SPACE_NOTES_ACTION,
        "notes",
        "便笺",
        "便签 笔记 notes SpaceNotes",
    ),
    (frame::JILU_ACTION, "jilu", "迹录", "记录 统计 jilu"),
    (
        frame::SPACE_LAYOUT_ACTION,
        "layout",
        "窗序",
        "窗口布局 布局 layout SpaceLayout chuangxu cx",
    ),
    (MIXER, "sound", "混音", "声音 音量 音频 SpaceSound"),
    (view::KEY_VIEW, "input", "键迹", "键鼠统计 按键 SpaceInput"),
    (
        view::MONITOR,
        "monitor",
        "机况统计",
        "流量记录 设备历史 monitor SpaceMonitor",
    ),
    (
        view::APP_NETWORK,
        "network",
        "应用网络",
        "网速 上传 下载 网络",
    ),
    (
        view::SYS_SETTINGS,
        "monitorsettings",
        "机况设置",
        "任务栏读数 流量设置",
    ),
    (SETTINGS, "settings", "SpaceTome 设置", "设置 偏好",),
    (
        PICK_COLOR,
        "picker",
        "屏幕取色 · SpaceColor",
        "取色 拾色 吸管 颜色 取色器 quse qs shise color picker eyedropper"
    ),
    (COLOR_STUDIO, "color-studio", "SpaceColor", "传统色 色卡 颜色收藏 调色 色轮 色盘 调色板 配色 颜色转换 颜色助手 yszs tiaose color studio HEX RGB HSV HSL CMYK"),
    (WRITING, "writing", "每日写作", "写作记录 录入字数"),
    (
        view::APP_HISTORY,
        "traffic",
        "流量历史",
        "历史流量 应用流量",
    ),
    (SOUND_HISTORY, "listening", "声音活动", "声音记录 播放历史"),
    (STORAGE, "storage", "数据与备份", "数据管理 存储"),
    (RUN_STATE, "state", "运行状态", "暂停键控 恢复键控 启用键控",),
    (
        view::APPEARANCE,
        "appearance",
        "外观与主题",
        "字体 字号 缩放 颜色 主题",
    ),
    (DASHBOARD, "dashboard", "主面板设置", "摘要 常用工具"),
    (SITE, "sites", "网页直达", "网站 网址 配置"),
    (FILES, "filters", "文件筛选", "Everything 类型 文件夹"),
    (
        DISPLAY,
        "display",
        "任务栏排版",
        "任务栏字体 栏距 让位 显示任务栏读数 隐藏读数 任务栏开关",
    ),
    (ADAPTER, "adapter", "网卡与采样", "网卡 切换网卡 采样间隔"),
    (TRAFFIC, "interval", "流量弹窗设置", "刷新间隔 应用流量设置"),
    (view::SYS_ALERTS, "alerts", "机况提醒", "提醒 阈值 通知"),
    (
        HOTKEY,
        "hotkey",
        "快捷键",
        "唤出快捷键 自定义快捷键 Shift Ctrl Alt 快捷键设置 改键"
    ),
    (
        KEY_MODES,
        "modes",
        "键控设置",
        "键控 空格快捷键 空格组合键 按词移动 第三候选 SpaceKeys",
    ),
    (
        SNIPPETS,
        "snippets",
        "文匣",
        "我的收藏 收藏 剪藏 wenxia wx 短语 常用语 snippets",
    ),
    (NEW_SNIPPET, "snippets.new", "新建短语", "文匣 剪藏 添加短语 新建收藏短语"),
    (FAVORITES, "snippets.favorites", "收藏", "重点收藏 文匣收藏 收藏短语 星标短语"),
    (SNIPPET_PREFS, "snippets.settings", "剪藏设置", "文匣设置 短语设置 剪藏字号 剪藏字体 剪藏应用范围"),
    (CLIP_KEYS, "clip.keys", "剪藏快捷键", "文匣快捷键 表情快捷键 符号快捷键 颜文字快捷键 历史粘贴 独立存储快捷键"),
    (WORD, "word", "按词移动", "切换 按词移动 键控"),
    (EXPAND, "expand", "概览", "今日概览 主面板 展开 数据面板"),
    (THIRD, "candidate", "右空格第三候选", "切换 第三候选 键控"),
    // Keep keyboard positions on the settings page stable. Machine also has its own tab.
    (
        MACHINE,
        "machine",
        "机况",
        "设备状态 处理器 内存 CPU GPU 温度 下载 上传",
    ),
    (
        CLIP,
        "clip",
        "剪藏",
        "剪贴板 剪切板 历史记录 纯文本 clipboard SpaceClip jiancang jianzhang jc",
    ),
    (CLIP_EMOJI, "clip.emoji", "表情", "emoji 表情输入 表情符号"),
    (CLIP_SYMBOLS, "clip.symbols", "符号", "symbol 特殊符号 标点 数学符号"),
    (CLIP_KAOMOJI, "clip.kaomoji", "颜文字", "kaomoji 文字符号 文字表情 颜表情"),
    (CLIP_STATS,"clip.stats","剪贴板统计","剪藏统计 剪贴板活动 复制粘贴 来源去向 迹录 clipboard"),
];

/// Real commands are independent of which gesture (if any) invokes them.
pub(crate) fn tool(id: u16) -> Option<space_core::engine::Tool> {
    use space_core::engine::{Action, Binding};
    let id = u8::try_from(id).ok()?;
    if !GLOBALS.contains(&id) {
        return None;
    }
    match Binding::by_id(id)?.action {
        Action::Command(tool) => Some(tool),
        _ => None,
    }
}

pub(crate) fn find(id: u16) -> Option<&'static Command> {
    ALL.iter().find(|cmd| cmd.id == id)
}
pub(crate) fn title(id: u16) -> &'static str {
    match id {
        0 => "唤出 SpaceTome",
        _ => find(id).map_or("未知操作", |cmd| cmd.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_stable_ids() {
        use space_core::engine::{Action, Binding};
        use std::collections::HashSet;
        let mut ids = HashSet::new();
        let mut slugs = HashSet::new();
        for command in ALL {
            assert!(ids.insert(command.id) && slugs.insert(command.slug));
            assert!(!command.name.is_empty());
        }
        let catalog: Vec<serde_json::Value> =
            serde_json::from_str(space_core::bindings::CATALOG).unwrap();
        assert_eq!(title(SETTINGS), "SpaceTome 设置");
        assert_ne!(title(SETTINGS), title(DASHBOARD));
        assert_eq!(
            catalog.iter().find(|cmd| cmd["id"] == SETTINGS).unwrap()["label"],
            title(SETTINGS)
        );
        assert_eq!(
            space_core::function_keys::ACTIONS
                .iter()
                .find(|(id, _)| u16::from(*id) == SETTINGS)
                .unwrap()
                .1,
            title(SETTINGS)
        );
        let keys: HashSet<u8> = GLOBALS.into_iter().skip(1).collect();
        assert_eq!(keys.len() + 1, GLOBALS.len());
        assert_eq!(
            keys,
            space_core::function_keys::ACTIONS
                .map(|a| a.0)
                .into_iter()
                .collect()
        );
        assert!(tool(0).is_none());
        assert!(tool(EXPAND).is_none());
        for id in keys {
            assert!(find(id.into()).is_some());
            assert_eq!(
                tool(id.into()).map(Action::Command),
                Some(Binding::by_id(id).unwrap().action)
            );
        }
    }
}
