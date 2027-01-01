use serde::{Deserialize, Serialize};
use space_storage::config;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const UI_SIZE: i32 = 16;
pub const READING_SIZE: i32 = 19;
pub const UI_RANGE: std::ops::RangeInclusive<i32> = 14..=20;
pub const READING_RANGE: std::ops::RangeInclusive<i32> = 14..=32;
pub const KEY_LABELS: [&str; 12] = [
    "打开剪藏",
    "历史前十条",
    "纯文本粘贴",
    "粘贴 1",
    "粘贴 2",
    "粘贴 3",
    "存入 1",
    "存入 2",
    "存入 3",
    "打开表情",
    "打开符号",
    "打开颜文字",
];
pub const DEFAULT_SLOTS: u8 = 3;
pub const MAX_SLOTS: u8 = u8::MAX;
// The original 12 binding IDs are persisted or shared with the launcher.
// New positions follow as (paste, store) pairs, without moving any old key.
pub fn slot_key(pos: u8, store: bool) -> usize {
    if pos <= DEFAULT_SLOTS {
        usize::from(pos) + if store { 5 } else { 2 }
    } else {
        KEY_LABELS.len() + usize::from(pos - DEFAULT_SLOTS - 1) * 2 + usize::from(store)
    }
}
pub fn slot_action(index: usize) -> Option<(u8, bool)> {
    match index {
        3..=5 => Some(((index - 2) as u8, false)),
        6..=8 => Some(((index - 5) as u8, true)),
        i if (KEY_LABELS.len()..=slot_key(MAX_SLOTS, true)).contains(&i) => {
            let n = i - KEY_LABELS.len();
            Some((DEFAULT_SLOTS + 1 + (n / 2) as u8, n % 2 == 1))
        }
        _ => None,
    }
}
pub fn key_label(index: usize) -> String {
    if let Some((pos, store)) = slot_action(index) {
        format!("{} {pos}", if store { "存入" } else { "粘贴" })
    } else {
        KEY_LABELS[index].to_owned()
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Key {
    pub mods: u8,
    pub vk: u16,
}
impl Key {
    pub const OFF: Self = Self { mods: 0, vk: 0 };
    pub fn chord(self, history: bool) -> crate::shortcuts::Shortcut {
        if self.mods == 0 {
            return crate::shortcuts::NONE;
        }
        let bits = ((self.mods & 1) << 1) | ((self.mods & 2) >> 1) | (self.mods & 4);
        crate::shortcuts::key(bits.into(), if history { 0 } else { self.vk.into() })
    }
    pub fn label(self, history: bool) -> String {
        if self.mods == 0 {
            return "已停用".into();
        }
        let mut label = String::new();
        if self.mods & 1 != 0 {
            label.push_str("Ctrl+");
        }
        if self.mods & 2 != 0 {
            label.push_str("Alt+");
        }
        if self.mods & 4 != 0 {
            label.push_str("Shift+");
        }
        if history {
            label.push_str("1–0");
        } else if (VK_F1..=VK_F12).contains(&self.vk) {
            label.push_str(&format!("F{}", self.vk - VK_F1 + 1));
        } else {
            label.push(char::from(self.vk as u8));
        }
        label
    }
    pub(super) fn valid(self, history: bool) -> bool {
        if self.mods == 0 {
            return true;
        }
        self.mods <= 7
            && self.mods & 3 != 0
            && !matches!(
                (self.mods, self.vk),
                (1, 65 | 67 | 86 | 88 | 89 | 90) | (2, VK_F4)
            )
            && ((48..=57).contains(&self.vk)
                || !history && matches!(self.vk,65..=90|VK_F1..=VK_F12))
    }
    fn matches(self, key: Self, history: bool) -> bool {
        self.mods != 0
            && key.mods == self.mods
            && (key.vk == self.vk || history && matches!(key.vk, 48..=57))
    }
}
pub fn modifiers() -> u8 {
    held(|v| unsafe { GetAsyncKeyState(i32::from(v)) < 0 })
}
pub fn local_modifiers() -> u8 {
    held(|v| unsafe { GetKeyState(i32::from(v)) < 0 })
}
fn held(down: impl Fn(u16) -> bool) -> u8 {
    if down(VK_LWIN) || down(VK_RWIN) || down(VK_RMENU) && down(VK_CONTROL) {
        return 8;
    }
    (down(VK_CONTROL) as u8) | (down(VK_MENU) as u8) << 1 | (down(VK_SHIFT) as u8) << 2
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    // Only load user faces when the picker opens. Cloning the settings for
    // a hotkey or a paint should not copy the whole library.
    #[serde(
        with = "super::kaomoji::prefs",
        skip_serializing_if = "Option::is_none"
    )]
    pub kaomoji: Option<std::sync::Arc<serde_json::Value>>,
    pub recording: bool,
    pub history: space_core::clip::HistoryPolicy,
    pub statistics: bool,
    pub resume: bool,
    pub slot_count: u8,
    // Sparse storage keeps unused positions out of the input hook's scan.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) extra_keys: std::collections::BTreeMap<u8, [Key; 2]>,
    pub sidebar: i32,
    pub category_width: i32,
    pub window_size: [i32; 2],
    pub position: Option<[i32; 2]>,
    pub lines: usize,
    pub picture_height: i32,
    /// 0 = pointer, 1 = Space, 2 = manual F3 only.
    pub preview: u8,
    pub hover_ms: u32,
    pub hotkeys: bool,
    pub keys: [Key; 9],
    // Keep the original nine entries in place for existing JSON files.
    pub panels: [Key; 2],
    // Extending either fixed array would invalidate older configurations.
    pub kaomoji_key: Key,
    pub excluded: String,
    pub number_apps: String,
    pub only: bool,
    pub ui_size: i32,
    pub reading_size: i32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            kaomoji: None,
            recording: false,
            history: Default::default(),
            statistics: true,
            resume: true,
            slot_count: DEFAULT_SLOTS,
            extra_keys: Default::default(),
            sidebar: 148,
            category_width: 156,
            window_size: [760, 720],
            position: None,
            lines: 8,
            picture_height: 200,
            preview: 0,
            hover_ms: 200,
            hotkeys: true,
            keys: [
                Key { mods: 2, vk: 86 },
                Key { mods: 1, vk: 49 },
                Key { mods: 5, vk: 86 },
                Key { mods: 3, vk: 49 },
                Key { mods: 3, vk: 50 },
                Key { mods: 3, vk: 51 },
                Key { mods: 3, vk: 52 },
                Key { mods: 3, vk: 53 },
                Key { mods: 3, vk: 54 },
            ],
            panels: [Key::OFF; 2],
            kaomoji_key: Key::OFF,
            excluded: "1Password, KeePass, KeePassXC, Bitwarden, Enpass".into(),
            number_apps: "chrome, msedge, firefox, Code, WindowsTerminal".into(),
            only: false,
            ui_size: UI_SIZE,
            reading_size: READING_SIZE,
        }
    }
}
fn contains(names: &str, app: &str) -> bool {
    names
        .split([',', '，', '、', ';', '；', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .any(|s| {
            let stem = s
                .len()
                .checked_sub(4)
                .and_then(|i| {
                    s.get(i..)
                        .filter(|tail| tail.eq_ignore_ascii_case(".exe"))
                        .map(|_| &s[..i])
                })
                .unwrap_or(s);
            stem.eq_ignore_ascii_case(app)
        })
}
impl Settings {
    fn bindings(&self) -> impl Iterator<Item = (usize, &Key)> {
        self.keys
            .iter()
            .chain(&self.panels)
            .chain(std::iter::once(&self.kaomoji_key))
            .enumerate()
            .filter(|(i, _)| slot_action(*i).is_none_or(|(pos, _)| pos <= self.slot_count))
            .chain(self.extra_keys.iter().flat_map(|(&pos, keys)| {
                keys.iter()
                    .enumerate()
                    .map(move |(store, key)| (slot_key(pos, store == 1), key))
            }))
    }
    pub fn key_count(&self) -> usize {
        (slot_key(self.slot_count, true) + 1).max(KEY_LABELS.len())
    }
    pub fn key(&self, index: usize) -> Key {
        if slot_action(index).is_some_and(|(pos, _)| pos > self.slot_count) {
            // A history restored independently can expose a position for
            // which the stored default is no longer an active binding.
            Key::OFF
        } else if index >= KEY_LABELS.len() {
            slot_action(index)
                .and_then(|(pos, store)| {
                    self.extra_keys
                        .get(&pos)
                        .map(|keys| keys[usize::from(store)])
                })
                .unwrap_or(Key::OFF)
        } else if index == 11 {
            self.kaomoji_key
        } else if index < self.keys.len() {
            self.keys[index]
        } else {
            self.panels[index - 9]
        }
    }
    pub(super) fn resize_slots(&mut self, count: u8) {
        self.update_slots(count, None);
    }
    fn update_slots(&mut self, count: u8, edited: Option<usize>) {
        let previous = std::mem::replace(&mut self.slot_count, count);
        // Any of the reactivated default chords may have been reassigned.
        // Preserve the explicit edit and existing actions, including host keys.
        for offset in previous..count.min(DEFAULT_SLOTS) {
            for store in [false, true] {
                let i = slot_key(offset + 1, store);
                if Some(i) != edited
                    && (self.occupied(i).is_some() || self.conflict(i, self.key(i)).is_some())
                {
                    self.keys[i] = Key::OFF;
                }
            }
        }
    }
    pub fn set_key(&mut self, index: usize, key: Key) {
        if index >= KEY_LABELS.len() {
            if let Some((pos, store)) = slot_action(index) {
                let pair = self.extra_keys.entry(pos).or_insert([Key::OFF; 2]);
                pair[usize::from(store)] = key;
                if *pair == [Key::OFF; 2] {
                    self.extra_keys.remove(&pos);
                }
            }
        } else if index == 11 {
            self.kaomoji_key = key
        } else if index < 9 {
            self.keys[index] = key
        } else {
            self.panels[index - 9] = key
        }
        if let Some((pos, _)) = slot_action(index) {
            if key != Key::OFF && pos > self.slot_count {
                self.update_slots(pos, Some(index));
            }
        }
    }
    pub fn active(&self) -> bool {
        self.hotkeys
            && (self.recording
                || self.kaomoji_key.mods != 0
                || self.panels.iter().any(|k| k.mods != 0))
    }
    pub(super) fn occupied(&self, i: usize) -> Option<&'static str> {
        let key = self.key(i);
        if key.mods == 0 {
            return None;
        }
        crate::shortcuts::host_conflict(i, key.chord(i == 1))
    }
    // Compiled on the UI thread when either mapping changes. Keep conflicts
    // in the saved map so a user can repair them from either editor.
    pub(super) fn resolved(&self) -> Self {
        let mut result = self.clone();
        for (i, _) in self.bindings() {
            if self.occupied(i).is_some() {
                result.set_key(i, Key::OFF);
            }
        }
        result
    }
    pub fn overlap(&self, id: u8, chord: crate::shortcuts::Shortcut) -> Option<String> {
        self.bindings()
            .find(|(i, k)| crate::shortcuts::routing::conflict(id, chord, *i, k.chord(*i == 1)))
            .map(|(i, _)| key_label(i))
    }
    pub fn excludes(&self, app: &str) -> bool {
        contains(&self.excluded, app)
    }
    pub(super) fn open_binding(&self, key: Key) -> Option<u16> {
        if !self.hotkeys || key.mods == 0 {
            return None;
        }
        crate::shortcuts::routing::REVEALS
            .into_iter()
            .find_map(|(i, id)| ((i != 0 || self.recording) && self.key(i) == key).then_some(id))
    }
    pub fn lookup(&self, key: Key, app: &str) -> Option<usize> {
        if !self.hotkeys
            || self.excludes(app)
            || app == "unknown"
            || app == "spacetome"
            || app.is_empty()
        {
            return None;
        }
        let (ix, _) = self.bindings().find(|(i, k)| k.matches(key, *i == 1))?;
        if !self.recording && !matches!(ix, 9..=11) {
            return None;
        }
        if ix == 1 && contains(&self.number_apps, app) != self.only {
            return None;
        }
        Some(ix)
    }
    pub(super) fn conflict(&self, index: usize, candidate: Key) -> Option<usize> {
        self.bindings()
            .find(|(i, k)| {
                *i != index
                    && candidate.mods != 0
                    && k.mods == candidate.mods
                    && (candidate.vk == k.vk
                        || index == 1 && matches!(k.vk, 48..=57)
                        || *i == 1 && matches!(candidate.vk, 48..=57))
            })
            .map(|(i, _)| i)
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.slot_count == 0
            || self
                .extra_keys
                .keys()
                .any(|&pos| pos <= DEFAULT_SLOTS || pos > self.slot_count)
        {
            return Err("独立存储位置与快捷键不匹配");
        }
        if self.excluded.len() > 8192 || self.number_apps.len() > 8192 {
            return Err("应用列表过长");
        }
        for (i, k) in self.bindings() {
            if !k.valid(i == 1) {
                return Err("请选择 Ctrl 或 Alt 搭配字母、数字或功能键，避开系统编辑键");
            }
            if self.conflict(i, *k).is_some() {
                return Err("快捷键与剪藏其他功能重复");
            }
        }
        Ok(())
    }
    pub fn load() -> Result<Self, &'static str> {
        let file = space_storage::profile().join("Config/SpaceClip.json");
        let Some(data) = config::read(&file).map_err(|_| "无法读取剪藏设置")? else {
            return Ok(Self::default());
        };
        let mut s: Self =
            serde_json::from_slice(config::json_bytes(&data)).map_err(|_| "剪藏设置格式有误")?;
        // A bad display preference must never disable the clipboard listener.
        s.ui_size = s.ui_size.clamp(*UI_RANGE.start(), *UI_RANGE.end());
        s.reading_size = s
            .reading_size
            .clamp(*READING_RANGE.start(), *READING_RANGE.end());
        s.lines = s.lines.clamp(1, 15);
        s.picture_height = s.picture_height.clamp(120, 360);
        s.hover_ms = s.hover_ms.min(2000);
        s.preview = s.preview.min(2);
        s.sidebar = s.sidebar.clamp(52, 320);
        s.category_width = s.category_width.clamp(112, 280);
        s.window_size[0] = s.window_size[0].clamp(460, 7680);
        s.window_size[1] = s.window_size[1].clamp(420, 4320);
        s.validate()?;
        Ok(s)
    }
    pub fn save(&self) -> Result<(), &'static str> {
        self.validate()?;
        let file = space_storage::profile().join("Config/SpaceClip.json");
        config::write(
            &file,
            &serde_json::to_vec_pretty(self).map_err(|_| "设置格式有误")?,
        )
        .map_err(|_| "无法保存剪藏设置")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extra_positions_have_independent_sparse_bindings() {
        let mut s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.slot_count, 3);
        s.recording = true;
        for n in 1..=MAX_SLOTS {
            for store in [false, true] {
                assert_eq!(slot_action(slot_key(n, store)), Some((n, store)));
            }
        }
        let k = Key { mods: 3, vk: 74 };
        let id = slot_key(255, true);
        s.set_key(id, k);
        s.validate().unwrap();
        assert_eq!(s.bindings().count(), 14);
        assert_eq!(s.conflict(4, k), Some(id));
        let json = serde_json::to_vec(&s).unwrap();
        let mut s: Settings = serde_json::from_slice(&json).unwrap();
        assert_eq!(s.lookup(k, "notepad"), Some(id));
        assert_eq!(s.lookup(k, "keepass"), None);
        assert_eq!(s.lookup(k, "spacetome"), None);
        // Window-local pinning does not compete with an external target,
        // while a global picker shortcut must report the actual position.
        assert_eq!(s.overlap(crate::shortcuts::PIN, k.chord(false)), None);
        assert_eq!(
            s.overlap(crate::commands::PICK_COLOR as u8, k.chord(false))
                .as_deref(),
            Some("存入 255")
        );
        s.recording = false;
        assert_eq!(s.lookup(k, "notepad"), None);
        s.set_key(id, Key::OFF);
        assert!(s.extra_keys.is_empty());
        s.recording = true;
        s.slot_count = 1;
        assert_eq!(s.lookup(s.keys[4], "notepad"), None);
        assert_eq!(s.lookup(s.keys[3], "notepad"), Some(3));
    }
    #[test]
    fn restored_positions_activate_edited_keys_without_reclaiming_other_actions() {
        let mut base = Settings {
            recording: true,
            slot_count: 1,
            ..Settings::default()
        };
        let paste2 = slot_key(2, false);
        let store3 = slot_key(3, true);
        let assigned = base.keys[paste2];
        base.set_key(9, assigned);
        base.set_key(10, base.keys[store3]);
        base.validate().unwrap();
        assert_eq!(base.key(paste2), Key::OFF);
        for index in [paste2, store3, slot_key(4, false)] {
            let mut s = base.clone();
            let key = Key { mods: 3, vk: 74 };
            s.set_key(index, key);
            s.validate().unwrap();
            assert_eq!(s.lookup(key, "notepad"), Some(index));
            assert_eq!(s.lookup(assigned, "notepad"), Some(9));
            assert_eq!(s.slot_count, slot_action(index).unwrap().0);
        }
        let mut s = base.clone();
        s.resize_slots(4);
        s.validate().unwrap();
        assert_eq!(s.key(paste2), Key::OFF);
        assert_eq!(s.key(store3), Key::OFF);
        assert_eq!(s.lookup(assigned, "notepad"), Some(9));
        assert_eq!(s.key(slot_key(2, true)), base.keys[slot_key(2, true)]);
        s.set_key(paste2, assigned);
        assert!(
            s.validate().is_err(),
            "explicit duplicate still needs confirmation"
        );
        base.set_key(store3, base.keys[slot_key(2, true)]);
        assert_eq!(base.key(slot_key(2, true)), Key::OFF);
        base.validate().unwrap();
    }
    #[test]
    fn old_keys_and_direct_panels() {
        let mut data = serde_json::to_value(Settings::default()).unwrap();
        for field in ["panels", "kaomoji_key", "ui_size", "reading_size"] {
            data.as_object_mut().unwrap().remove(field);
        }
        let mut cfg: Settings = serde_json::from_value(data).unwrap();
        assert_eq!(cfg.key(9).mods, 0);
        assert_eq!(cfg.key(11), Key::OFF);
        let face = Key { mods: 3, vk: 76 };
        cfg.set_key(11, face);
        assert!(cfg.active());
        assert_eq!(cfg.lookup(face, "notepad"), Some(11));
        assert_eq!(cfg.open_binding(face), Some(crate::commands::CLIP_KAOMOJI));
        assert_eq!(cfg.conflict(9, face), Some(11));
        assert_eq!(
            serde_json::to_value(&cfg).unwrap()["panels"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        cfg.set_key(11, Key::OFF);
        assert!(!cfg.active());
        assert_eq!((cfg.ui_size, cfg.reading_size), (16, 19));
        assert_eq!(cfg.key(1).chord(true).label(), "Ctrl + 数字");
        assert_eq!(cfg.key(0).chord(false).label(), "Alt + V");
        assert_eq!(cfg.conflict(10, Key { mods: 1, vk: 48 }), Some(1));
        assert_eq!(cfg.conflict(1, Key { mods: 3, vk: 48 }), Some(3));
        cfg.set_key(9, Key { mods: 1, vk: 57 });
        assert!(cfg.validate().is_err());
        let emoji = Key { mods: 3, vk: 69 };
        cfg.set_key(9, emoji);
        cfg.set_key(10, Key { mods: 3, vk: 83 });
        assert!(cfg.validate().is_ok() && cfg.active());
        assert_eq!(cfg.open_binding(emoji), Some(crate::commands::CLIP_EMOJI));
        assert_eq!(
            cfg.open_binding(cfg.key(10)),
            Some(crate::commands::CLIP_SYMBOLS)
        );
        assert_eq!(cfg.open_binding(cfg.key(0)), None);
        cfg.recording = true;
        assert_eq!(cfg.open_binding(cfg.key(0)), Some(crate::commands::CLIP));
        assert_eq!(cfg.open_binding(cfg.key(2)), None);
        cfg.recording = false;
        assert_eq!(cfg.lookup(emoji, "notepad"), Some(9));
        assert_eq!(cfg.lookup(cfg.key(10), "notepad"), Some(10));
        assert_eq!(cfg.lookup(emoji, "KeePass"), None);
        assert_eq!(cfg.lookup(cfg.key(1), "notepad"), None);
        cfg.hotkeys = false;
        assert!(!cfg.active());
        assert_eq!(cfg.open_binding(emoji), None);
    }
    #[test]
    fn resolve_old_conflicts_without_mutating_saved_keys() {
        let mut cfg = Settings {
            recording: true,
            ..Default::default()
        };
        let pin = Key { mods: 1, vk: 68 };
        cfg.set_key(9, pin);
        let alt_v = cfg.key(0);
        let live = cfg.resolved();
        assert_eq!(live.open_binding(pin), None);
        assert_eq!(cfg.key(9), pin);
        assert_eq!(live.open_binding(alt_v), Some(crate::commands::CLIP));
        assert_eq!(
            cfg.overlap(crate::shortcuts::PIN, alt_v.chord(false)),
            Some(KEY_LABELS[0].into())
        );
        assert_eq!(cfg.occupied(9), Some("暂停自动收起"));
        assert_eq!(cfg.occupied(1), None);
    }
    #[test]
    fn rules() {
        let mut s = Settings {
            recording: true,
            ..Default::default()
        };
        let k = Key { mods: 1, vk: 48 };
        assert_eq!(s.lookup(k, "chrome"), None);
        assert_eq!(s.lookup(k, "notepad"), Some(1));
        assert_eq!(s.lookup(k, "unknown"), None);
        assert_eq!(s.lookup(k, "spacetome"), None);
        assert_eq!(s.lookup(k, "keepass"), None);
        s.only = true;
        s.number_apps = "WinWord.EXE， notepad.exe".into();
        assert_eq!(s.lookup(k, "winword"), Some(1));
        assert_eq!(s.lookup(k, "wordpad"), None);
        assert_eq!(s.lookup(Key { mods: 3, vk: 54 }, "wordpad"), Some(8));
        s.keys[7] = k;
        assert!(s.validate().is_err());
        s.keys[7] = Key { mods: 3, vk: 70 };
        assert!(s.validate().is_ok());
    }
}
