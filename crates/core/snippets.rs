//! Stable collection IDs, label badges and compatibility with legacy SpaceNotes settings. No phrase bodies.
use serde::{Deserialize, Serialize};

pub const STYLE: &str = "Config/SpaceNotes/SnippetStyle.json";
pub const INDEX: &str = "Config/SpaceNotes/SnippetTags.json";
pub const WINDOW: &str = "SpaceNotes.Snippets";
pub const COMMAND: &str = "--snippets";
pub const TAG_PREFIX: &str = "--tag-id=";
pub const NEW: &str = "--new-snippet";
pub const SETTINGS: &str = "--snippet-settings";
pub const FAVORITES: &str = "--favorites";

pub mod shortcuts {
    use serde::{Deserialize, Serialize};
    pub const CTRL: u16 = 0x200;
    pub const ALT: u16 = 0x400;
    pub const SHIFT: u16 = 0x800;
    pub const WHEEL: u16 = 0x100;
    pub const LIST: u8 = 1;
    pub const TAG: u8 = 2;
    pub const EDIT: u8 = 4;
    pub const PREFS: u8 = 8;
    const ALL: u8 = LIST | TAG | EDIT | PREFS;

    macro_rules! shortcuts {
    ($($cmd:ident,$title:literal,$key:expr,$scope:expr;)+) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
        pub enum Cmd { $($cmd,)+ }
        impl Cmd {
            pub const ROWS:&'static [Self]=&[$(Self::$cmd,)+];
            pub fn label(self)->&'static str {match self {$(Self::$cmd=>$title,)+}}
            pub fn default_key(self)->u16 {match self {$(Self::$cmd=>$key,)+}}
            pub fn scope(self)->u8 {match self {$(Self::$cmd=>$scope,)+}}
        }
    }
}
    shortcuts! {
        New,"新建短语",CTRL|78,LIST;
        AddTag,"新建标签",CTRL|SHIFT|78,LIST;
        Find,"搜索短语",CTRL|70,LIST;
        Prefs,"开关设置",CTRL|188,LIST|PREFS;
        Pin,"暂停自动收起",CTRL|68,ALL;
        PinAlt,"暂停自动收起备用键",CTRL|84,ALL;
        Prev,"上一条",38,LIST;
        Next,"下一条",40,LIST;
        Copy,"复制短语",13,LIST;
        Edit,"编辑短语",CTRL|69,LIST;
        Rename,"改名或编辑所选",113,LIST|PREFS;
        SaveTag,"保存标签",13,TAG;
        Save,"保存短语",CTRL|83,EDIT;
        SaveAlt,"保存备用键",CTRL|13,EDIT;
        Zoom,"调整所在栏字号",CTRL|WHEEL,LIST|PREFS;
        Cancel,"取消、清空或关闭",27,ALL;
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: u32,
    pub name: String,
    pub count: usize,
}

impl Tag {
    pub fn key(&self) -> String {
        format!("wenxia:{}", self.id)
    }
}

// The two indices in SnippetStyle.json refer to these ordered sets.
// Both the tag editor and the launcher must resolve missing styles identically.
pub const ICON_FONT: &str = "Segoe MDL2 Assets";
pub const COLORS: [u32; 10] = [
    0x345eb2, 0x087660, 0x8042a6, 0xb34d20, 0x076b91, 0xaa3960, 0x556d26, 0x5246ac, 0x936011,
    0x52657b,
];
// Stored icon indices are append-only. Each new choice includes a matching
// color so creating a group stays a single decision.
pub const ICONS: [(&str, &str); 15] = [
    ("\u{e8ec}", "标签"),
    ("\u{e8bd}", "提示词"),
    ("\u{e80f}", "通用"),
    ("\u{e81d}", "地址"),
    ("\u{e71b}", "网址"),
    ("\u{e70f}", "写作"),
    ("\u{e775}", "翻译"),
    ("\u{e715}", "邮件"),
    ("\u{e943}", "代码"),
    ("\u{e787}", "日历"),
    ("\u{ea80}", "灵感"),
    ("\u{e82d}", "资料"),
    ("\u{e930}", "待办"),
    ("\u{e821}", "工作"),
    ("\u{e77b}", "人物"),
];

pub const BUILTINS: [(&str, usize); 3] = [("提示词", 1), ("通用", 2), ("网址", 4)];

pub fn builtin(name: &str) -> Option<usize> {
    BUILTINS
        .iter()
        .find_map(|&(n, icon)| (n == name).then_some(icon))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    pub color: usize,
    pub icon: usize,
}
impl Badge {
    pub fn choice(icon: usize) -> Option<Self> {
        const TINTS: [usize; ICONS.len()] = [9, 0, 1, 3, 4, 5, 7, 2, 6, 3, 8, 0, 1, 7, 5];
        TINTS.get(icon).map(|&color| Self { color, icon })
    }
    pub fn automatic(i: usize, name: &str) -> Self {
        if let Some(b) = builtin(name).and_then(Self::choice) {
            return b;
        }
        let icon = match name {
            s if s.contains("提示词") || s.contains("回复") => 1,
            "通用" | "常用" => 2,
            "地址" | "住址" => 3,
            s if s.contains("网址") || s.contains("链接") => 4,
            "写作" => 5,
            "翻译" => 6,
            "邮件" | "邮箱" => 7,
            "代码" => 8,
            "日期" | "日历" => 9,
            _ => ICONS.iter().position(|entry| entry.1 == name).unwrap_or(0),
        };
        Self { color: i % 8, icon }
    }
    pub fn valid(self) -> bool {
        self.color < COLORS.len() && self.icon < ICONS.len()
    }
    pub fn ink(self) -> u32 {
        COLORS[self.color]
    }
    pub fn glyph(self) -> &'static str {
        ICONS[self.icon].0
    }
}
